// SPDX-FileCopyrighcratetText: 2026 Matthias Kraus <info@opengeomesh.org>
//
// SPDX-License-Identifier: LGPL-3.0-or-later

use axum::body::Bytes;
use http::HeaderValue;
use http::Request;
use http::header::DATE;
use httpsig_hyper::ContentDigest;
use httpsig_hyper::ContentDigestType;
use httpsig_hyper::MessageSignatureReq;
use httpsig_hyper::prelude::*;

pub(crate) mod key_provider;
mod key_resolver;
pub mod validation_layer;

// TODO: const convert to HttpMessageComponentId when language feature is stabilized
const COVERED_COMPONENTS: &[&str] = &[
    "@method",
    "@target-uri",
    "content-digest",
    "content-length",
    "date",
];

/// Adds a http-signature to the given request.
///
/// The sender also needs to expose the public key used to generate the signature.
/// The receiver can then validate the signature and therefore the origin of
/// the request.
///
/// Note: Signed requests prove the identity of the sender but do not
/// encrypt nor affect its payload.
pub async fn with_http_signature<S, B>(
    req: Request<B>,
    key_id: &str,
    key: &S,
) -> Request<B>
where
    S: SigningKey + Send + Sync,
    B: http_body::Body + Send + Sync + From<Bytes>,
    <B as http_body::Body>::Data: Send
{
    // build signature params that indicates objects to be signed
    let covered_components = COVERED_COMPONENTS
        .iter()
        .map(|v| message_component::HttpMessageComponentId::try_from(*v))
        .collect::<Result<Vec<_>, _>>()
        // this will never fail as the COVERED_COMPONENTS list is fixed
        .unwrap();
    // this will never fail as the COVERED_COMPONENTS list is fixed
    let mut signature_params = HttpSignatureParams::try_new(&covered_components).unwrap();

    // set signing/verifying key information, alg and keyid with ed25519
    signature_params.set_key_info(key);
    // overwrite keyid from key with id from param
    signature_params.set_keyid(key_id);

    let cd_type = ContentDigestType::Sha256;
    let (mut parts, body) = req.into_parts();
    let (body_bytes, digest): (Bytes, String) = body
        .into_bytes_with_digest(&cd_type)
        .await
        .map_err(|_| ())
        .unwrap();
    parts.headers.insert(
        "content-digest",
        HeaderValue::from_str(&format!("{cd_type}=:{digest}:"))
            .expect("Failed to add message digest as Header. This should never happen"),
    );
    parts
        .headers
        .insert("content-length", body_bytes.len().into());
    parts.headers.insert(
        "host",
        HeaderValue::from_str(parts.uri.authority().map(|a| a.as_str()).unwrap_or(""))
            .expect("Failed to add host as header. This should never happen"),
    );

    let now = time_format::now().expect("Failed to get time");
    parts
        .headers
        .entry(DATE)
        .or_insert(HeaderValue::from_str(&time_format::format_iso8601_utc(now).unwrap()).unwrap());
    let mut req = Request::from_parts(parts, body_bytes.into());

    // set signature with custom signature name
    req.set_message_signature(&signature_params, key, Some("ocm"))
        .await
        .unwrap();

    if let Some(sig_value) = req.headers_mut().get_mut("signature") {
        let value = sig_value.to_str().unwrap().to_string();
        let (sig, value) = value.split_once("=").unwrap();
        *sig_value = format!("{sig}=:{value}:").try_into().unwrap();
    };

    req
}
