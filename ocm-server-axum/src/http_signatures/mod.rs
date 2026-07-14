// SPDX-FileCopyrighcratetText: 2026 Matthias Kraus <info@opengeomesh.org>
//
// SPDX-License-Identifier: LGPL-3.0-or-later

use axum::body::Bytes;
use axum::response::IntoResponse;
use http::HeaderValue;
use http::Request;
use http::Response;
use http::StatusCode;
use http::header::DATE;
use httpsig_hyper::prelude::message_component::HttpMessageComponentId;
use httpsig_hyper::ContentDigest;
use httpsig_hyper::ContentDigestType;
use httpsig_hyper::HyperSigError;
use httpsig_hyper::HyperSigResult;
use httpsig_hyper::MessageSignature;
use httpsig_hyper::MessageSignatureReq;
use httpsig_hyper::prelude::*;

pub(crate) mod key_provider;
mod key_resolver;
pub mod validation_layer;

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
pub async fn with_http_signature<S: SigningKey + Send + Sync>(
    req: Request<reqwest::Body>,
    key_id: &str,
    key: &S,
) -> Request<reqwest::Body> {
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
    let mut req = Request::from_parts(parts, reqwest::Body::from(body_bytes));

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

async fn validate_ocm_http_signature<B>(
    req: &Request<B>,
    allow_http_fallback: bool,
) -> Result<String, Response<axum::body::Body>>
where
    B: http_body::Body + Send + Sync,
{
    match req.get_alg_key_ids() {
        Ok(signatures) => {
            let mut last_error =
                (StatusCode::UNAUTHORIZED, "No valid signature found").into_response();
            let mut signature_found = false;
            let mut valid_key_id = None;
            // check if there is at least one signature for which the public key can be resolved
            // using OCM discovery and where the signature is valid
            for signature in signatures {
                if signature.0 == "ocm" {
                    if !signature_found {
                        signature_found = true;
                        let (_algorithm_name, key_id) = signature.1;
                        let key_id = key_id.unwrap();

                        let public_key = match key_resolver::try_discover_public_key(
                            &key_id,
                            allow_http_fallback,
                        )
                        .await
                        {
                            Ok(pk) => pk,
                            Err(e) => {
                                last_error = e;
                                continue;
                            }
                        };

                        let res = receiver(req, &public_key, &key_id)
                            .await
                            .map_err(hypersig_error_to_response);

                        if res.is_ok() {
                            valid_key_id = Some(key_id);
                        } else {
                            last_error = res.into_response();
                        }
                    } else {
                        valid_key_id = None;
                        last_error = hypersig_error_to_response(HyperSigError::InvalidSignature(
                            "Duplicated 'ocm' signature".to_string(),
                        ));
                    }
                }
            }
            if let Some(valid_key_id1) = valid_key_id {
                Ok(valid_key_id1)
            } else {
                Err(last_error)
            }
        }
        Err(e) => Err(hypersig_error_to_response(e)),
    }
}

/// Receiver function that verifies a request with a signature of ed25519
async fn receiver<B>(
    req: &Request<B>,
    public_key: &PublicKey,
    key_id: &str,
) -> HyperSigResult<String>
where
    B: http_body::Body + Send + Sync,
{
    let signature_params = req.get_signature_params()?;
    let signature_params_ocm = signature_params.get("ocm").unwrap();
    if !COVERED_COMPONENTS
        .iter()
        .all(|&component| signature_params_ocm.covered_components.contains(&HttpMessageComponentId::try_from(component).unwrap()))
    {
        return Err(HyperSigError::InvalidSignature(
            "Not all required signature components covered!".to_string(),
        ));
    }

    req.verify_message_signature(public_key, Some(key_id)).await
}

fn hypersig_error_to_response(e: httpsig_hyper::HyperSigError) -> Response<axum::body::Body> {
    match e {
        httpsig_hyper::HyperSigError::NoSignatureHeaders(e) => {
            (StatusCode::UNAUTHORIZED, e.to_string()).into_response()
        }
        httpsig_hyper::HyperSigError::FailedToStrSignatureHeaders(e) => {
            (StatusCode::NOT_ACCEPTABLE, e.to_string()).into_response()
        }
        httpsig_hyper::HyperSigError::InvalidHeaderValue(e) => {
            (StatusCode::NOT_ACCEPTABLE, e.to_string()).into_response()
        }
        httpsig_hyper::HyperSigError::InvalidComponentName(e) => {
            (StatusCode::NOT_ACCEPTABLE, e.to_string()).into_response()
        }
        httpsig_hyper::HyperSigError::InvalidComponentParam(e) => {
            (StatusCode::NOT_ACCEPTABLE, e.to_string()).into_response()
        }
        httpsig_hyper::HyperSigError::InvalidSignature(e) => {
            (StatusCode::UNAUTHORIZED, e.to_string()).into_response()
        }
        httpsig_hyper::HyperSigError::HttpSigError(http_sig_error) => {
            sig_error_to_response(http_sig_error)
        }
    }
}
fn sig_error_to_response(e: httpsig_hyper::prelude::HttpSigError) -> Response<axum::body::Body> {
    match e {
        HttpSigError::Base64DecodeError(e) => {
            (StatusCode::NOT_ACCEPTABLE, e.to_string()).into_response()
        }
        HttpSigError::ParsePrivateKeyError(e) => {
            (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response()
        }
        HttpSigError::ParsePublicKeyError(e) => {
            (StatusCode::NOT_ACCEPTABLE, e.to_string()).into_response()
        }
        HttpSigError::ParseSignatureError(e) => {
            (StatusCode::NOT_ACCEPTABLE, e.to_string()).into_response()
        }
        HttpSigError::InvalidSignature(e) => {
            (StatusCode::NOT_ACCEPTABLE, e.to_string()).into_response()
        }
        HttpSigError::ParseSFVError(e) => {
            (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response()
        }
        HttpSigError::InvalidComponentName(e) => {
            (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response()
        }
        HttpSigError::InvalidComponentParam(e) => {
            (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response()
        }
        HttpSigError::InvalidComponentId(e) => {
            (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response()
        }
        HttpSigError::InvalidComponent(e) => {
            (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response()
        }
        HttpSigError::InvalidSignatureParams(e) => {
            (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response()
        }
        HttpSigError::BuildSignatureHeaderError(e) => {
            (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response()
        }
        HttpSigError::BuildSignatureBaseError(e) => {
            (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response()
        }
        HttpSigError::ExpiredSignatureParams(e) => {
            (StatusCode::NOT_ACCEPTABLE, e.to_string()).into_response()
        }
        HttpSigError::NotYetImplemented(e) => {
            (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response()
        }
        HttpSigError::InvalidAlgorithmName(e) => {
            (StatusCode::NOT_ACCEPTABLE, e.to_string()).into_response()
        }
    }
}
