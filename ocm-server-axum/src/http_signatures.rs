// SPDX-FileCopyrightText: 2026 Matthias Kraus <info@opengeomesh.org>
//
// SPDX-License-Identifier: LGPL-3.0-or-later

use std::str::FromStr;

use axum::Json;
use axum::body::Bytes;
use axum::middleware::Next;
use axum::response::IntoResponse;
use http::HeaderValue;
use http::Request;
use http::Response;
use http::StatusCode;
use http::Uri;
use http::header::DATE;
use http_body_util::BodyExt;
use http_body_util::Full;
use httpsig_hyper::ContentDigest;
use httpsig_hyper::ContentDigestType;
use httpsig_hyper::HyperSigResult;
use httpsig_hyper::MessageSignature;
use httpsig_hyper::MessageSignatureReq;
use httpsig_hyper::prelude::*;
use ocm_types::share::SendingServer;
use opencloudmesh::discovery::discover;

use crate::http_client::ReqwestClient;

pub(crate) mod key_provider {
    use ed25519_compact::SecretKey;
    use tokio::fs::File;
    use tokio::fs::OpenOptions;
    use tokio::io::AsyncReadExt;
    use tokio::io::AsyncWriteExt;

    use std::io::ErrorKind;

    use std::fmt::Display;

    #[derive(Debug)]
    pub enum SecretKeyError {
        IO(std::io::Error),
        InvalidKey(String),
    }

    impl From<std::io::Error> for SecretKeyError {
        fn from(value: std::io::Error) -> Self {
            Self::IO(value)
        }
    }

    impl Display for SecretKeyError {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            match self {
                SecretKeyError::IO(error) => write!(
                    f,
                    "Failed to get secret key from '{CONFIG_PATH}{SECRET_KEY_FILE}': {error}"
                ),
                SecretKeyError::InvalidKey(error) => write!(
                    f,
                    "Invalid secret key in '{CONFIG_PATH}{SECRET_KEY_FILE}': {error}"
                ),
            }
        }
    }

    // TODO proper config file location
    pub(crate) const CONFIG_PATH: &str = ".config/ocm-server-axum/";

    pub(crate) const SECRET_KEY_FILE: &str = "secret_key";

    pub async fn get_or_create_secret_key() -> Result<SecretKey, SecretKeyError> {
        // TODO check restricted read permissions
        let secret_key_path = CONFIG_PATH.to_string() + SECRET_KEY_FILE;

        match File::open(&secret_key_path).await {
            Ok(file) => Ok(read_secret_key_from_file(file).await?),
            Err(e) if e.kind() == ErrorKind::NotFound => {
                Ok(generate_secret_key_and_write_to_file(&secret_key_path).await?)
            }
            Err(e) => Err(e)?,
        }
    }

    pub(crate) async fn generate_secret_key_and_write_to_file(
        path: &str,
    ) -> Result<SecretKey, std::io::Error> {
        // TODO config folder should be created with 700 mask
        tokio::fs::create_dir_all(CONFIG_PATH).await?;
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            // make sure only the owner may read/write the private key!
            .mode(0o600)
            .open(path)
            .await?;
        let key_pair = ed25519_compact::KeyPair::generate();
        file.write_all(key_pair.sk.to_pem().as_bytes()).await?;
        Ok(key_pair.sk)
    }

    pub(crate) async fn read_secret_key_from_file(
        mut file: File,
    ) -> Result<SecretKey, SecretKeyError> {
        let mut buffer = String::new();
        file.read_to_string(&mut buffer).await?;
        SecretKey::from_pem(&buffer).map_err(|e| SecretKeyError::InvalidKey(e.to_string()))
    }
}

const COVERED_COMPONENTS: &[&str] = &[
    "@request-target",
    "content-length",
    "date",
    "digest",
    "host",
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
        "digest",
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
    // FIXME make sure date header is set
    let mut req = Request::from_parts(parts, reqwest::Body::from(body_bytes));

    // set signature with custom signature name
    req.set_message_signature(&signature_params, key, None)
        .await
        .unwrap();
    // TODO validate outgoing signatures?
    // let public_key = key.clone().public_key();
    // req.verify_message_signature(&public_key, Some(key_id))
    //     .await
    //     .expect("Invalid signature generated!");

    req
}

pub async fn ocm_signature_validation_middleware(
    request: Request<axum::body::Body>,
    next: Next,
) -> Response<axum::body::Body> {
    let (parts, body) = request.into_parts();

    let try_body_bytes = body.collect().await;
    match try_body_bytes {
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
        Ok(body_bytes) => {
            let bytes = body_bytes.to_bytes();
            let request = Request::from_parts(parts.clone(), Full::new(bytes.clone()));

            // FIXME allow_http_fallback should be false by default!!
            let key_id = match validated_ocm_http_signature(&request, true).await {
                Ok(key_id) => key_id,
                Err(e) => return e,
            };
            // Unwraps are safe here as we already know the key_id was sucessfully used for
            // discovery
            let sending_server =
                SendingServer::from(Uri::try_from(key_id).unwrap().authority().unwrap().as_str());

            let mut request = Request::from_parts(parts, axum::body::Body::from(bytes));
            request.extensions_mut().insert(sending_server);

            next.run(request).await
        }
    }
}

async fn validated_ocm_http_signature<B>(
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
            // check if there is at least one signature for which the public key can be resolved
            // using OCM discovery and where the signature is valid
            for signature in signatures {
                let (algorithm_name, key_id) = signature.1;
                let algorithm_name = algorithm_name.unwrap();
                let key_id = key_id.unwrap();

                let public_key =
                    match try_discover_public_key(&algorithm_name, &key_id, allow_http_fallback)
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
                    return Ok(key_id);
                } else {
                    last_error = res.into_response();
                }
            }
            Err(last_error)
        }
        Err(e) => Err((StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response()),
    }
}

async fn try_discover_public_key(
    algorithm_name: &httpsig_hyper::prelude::AlgorithmName,
    key_id: &str,
    allow_http_fallback: bool,
) -> Result<PublicKey, Response<axum::body::Body>> {
    #[cfg(feature = "tracing")]
    if allow_http_fallback {
        tracing::warn!("Discovering HTTP Signing Key with HTTP Fallback enabled!");
    }
    let fqdn = Uri::from_str(key_id).unwrap_or_else(|e| panic!("Invalid keyId '{key_id}' {e}"));
    // TODO pass in http client
    let sender_discovery = discover(&ReqwestClient::new(None, allow_http_fallback).await, &fqdn)
        .await
        .map_err(|e| (e.status_code(), Json(ocm_types::error::Error::from(e))).into_response())?;

    // This just assumes the provided key matches the algorithm used for the signature
    let public_key = PublicKey::from_pem(
        algorithm_name,
        &sender_discovery.public_key.unwrap().public_key_pem,
    )
    .map_err(sig_error_to_response)?;
    Ok(public_key)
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
    // FIXME make sure all required signature components are available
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
