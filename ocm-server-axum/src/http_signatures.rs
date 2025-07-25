use std::fmt::Debug;
use std::io::ErrorKind;
use std::str::FromStr;

use axum::body::Bytes;
use axum::middleware::Next;
use axum::response::IntoResponse;
use ed25519_compact::SecretKey;
use http::HeaderValue;
use http::Request;
use http::Response;
use http::StatusCode;
use http::Uri;
use http_body_util::BodyExt;
use http_body_util::Full;
use httpsig_hyper::ContentDigest;
use httpsig_hyper::ContentDigestType;
use httpsig_hyper::HyperSigResult;
use httpsig_hyper::MessageSignature;
use httpsig_hyper::MessageSignatureReq;
use httpsig_hyper::prelude::*;
use opencloudmesh::discovery::discover;
use tokio::fs::File;
use tokio::io::AsyncReadExt;
use tokio::io::AsyncWriteExt;

use crate::http_client::ReqwestClient;

pub async fn get_or_create_secret_key() -> Result<SecretKey, std::io::Error> {
    // TODO proper config file location
    // FIXME check restricted read permissions
    let secret_key_path = ".config/ocm-server-axum/secret_key";

    match File::open(secret_key_path).await {
        Ok(file) => read_secret_key_from_file(file).await,
        Err(e) if e.kind() == ErrorKind::NotFound => {
            generate_secret_key_and_write_to_file(secret_key_path).await
        }
        Err(e) => Err(e),
    }
}

async fn generate_secret_key_and_write_to_file(path: &str) -> Result<SecretKey, std::io::Error> {
    // FIXME restrict read permissions
    let config_path = ".config/ocm-server-axum/";
    tokio::fs::create_dir_all(config_path).await?;
    let mut file = File::create_new(path).await?;
    let key_pair = ed25519_compact::KeyPair::generate();
    file.write_all(key_pair.sk.to_pem().as_bytes()).await?;
    Ok(key_pair.sk)
}

async fn read_secret_key_from_file(mut file: File) -> Result<SecretKey, std::io::Error> {
    let mut buffer = String::new();
    file.read_to_string(&mut buffer).await?;
    // TODO proper errors
    SecretKey::from_pem(&buffer).map_err(|e| std::io::Error::new(ErrorKind::Other, e.to_string()))
}

const COVERED_COMPONENTS: &[&str] = &[
    "@request-target",
    "content-length",
    "date",
    "digest",
    "host"
];
// headers = {
//     '(request-target)': 'post /path',
//     'content-length': length_of(payload),
//     'date': current_gmt_datetime(),  # Use a function to get the current GMT date as 'D, d M Y H:i:s T'
//     'digest': 'SHA-256=' + base64_encode(hash('sha256', utf8_encode(payload))),
//     'host': 'recipient-fqdn',
// }
pub async fn signer(req: Request<reqwest::Body>, key_id: &str, key: &SecretKey) -> Request<reqwest::Body>
// where
//     B: Send + Body + Sync + Clone,
//     <B as Body>::Data: Send,
{
    // build signature params that indicates objects to be signed
    let covered_components = COVERED_COMPONENTS
        .iter()
        .map(|v| message_component::HttpMessageComponentId::try_from(*v))
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    let mut signature_params = HttpSignatureParams::try_new(&covered_components).unwrap();

    // set signing/verifying key information, alg and keyid with ed25519
    // FIXME avoid clone
    let signing_key = httpsig_hyper::prelude::SecretKey::Ed25519(key.clone());
    signature_params.set_key_info(&signing_key);
    // overwrite keyid from key with id from param
    signature_params.set_keyid(key_id);
    dbg!(&signature_params);
    // let mut req = req.set_content_digest(&ContentDigestType::Sha256)
    //     .await
    //     .unwrap();
   
    let cd_type = ContentDigestType::Sha256;
    let (mut parts, body) = req.into_parts();
    let (body_bytes, digest): (Bytes , String) = body.into_bytes_with_digest(&cd_type).await.map_err(|_| ()).unwrap();
    parts.headers
      .insert("digest", format!("{cd_type}=:{digest}:").parse().unwrap());
    parts.headers
      .insert("content-length", body_bytes.len().into());
    parts.headers
        .insert("host", HeaderValue::from_str(parts.uri.authority().map_or("", |a| a.as_str())).unwrap());
    let mut req = Request::from_parts(parts, reqwest::Body::from(body_bytes));

    // set signature with custom signature name
    req.set_message_signature(&signature_params, &signing_key, None)
        .await
        .unwrap();
    let public_key = signing_key.public_key();
    req.verify_message_signature(&public_key, Some(key_id))
        .await
        .expect("Invalid signature generated!");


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
            // do something with `request`...
            match request.get_key_ids() {
                Ok(a) => {
                    dbg!(&a);
                    let key_id = a.first().unwrap().1;
                    match validated_ocm_http_signature(&request, key_id).await {
                        Ok(asdf) => dbg!(asdf),
                        Err(e) => return e.into_response(),
                    }
                }
                Err(e) => {
                    return (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response();
                }
            };

            let request = Request::from_parts(parts, axum::body::Body::from(bytes));

            next.run(request).await
        } // do something with `response`...
    }
}

async fn validated_ocm_http_signature<B>(
    req: &Request<B>,
    key_id: &str,
) -> Result<String, impl IntoResponse>
where
    B: http_body::Body + Send + Sync + Debug,
{
    // let http_client = todo!();
    let fqdn = Uri::from_str(key_id).unwrap();
    let sender_discovery = discover(&ReqwestClient, &fqdn).await.unwrap();
    dbg!(&req);
    dbg!(&key_id);
    dbg!(&fqdn);
    dbg!(&sender_discovery);
    let public_key = PublicKey::from_pem(&sender_discovery.public_key.unwrap().public_key_pem)
        .map_err(sig_error_to_response)?;
    receiver_ed25519(req, &public_key, key_id)
        .await
        .map_err(hypersig_error_to_response)
}

/// Receiver function that verifies a request with a signature of ed25519
async fn receiver_ed25519<B>(
    req: &Request<B>,
    public_key: &PublicKey,
    key_id: &str,
) -> HyperSigResult<String>
where
    B: http_body::Body + Send + Sync,
{
    // verify signature with checking key_id
    req.verify_message_signature(public_key, Some(key_id)).await
}

fn hypersig_error_to_response(
    e: httpsig_hyper::HyperSigError,
) -> Result<(), Response<axum::body::Body>> {
    match e {
        httpsig_hyper::HyperSigError::NoSignatureHeaders(e) => {
            Err((StatusCode::UNAUTHORIZED, e.to_string()).into_response())
        }
        httpsig_hyper::HyperSigError::FailedToStrSignatureHeaders(e) => {
            Err((StatusCode::NOT_ACCEPTABLE, e.to_string()).into_response())
        }
        httpsig_hyper::HyperSigError::InvalidHeaderValue(e) => {
            Err((StatusCode::NOT_ACCEPTABLE, e.to_string()).into_response())
        }
        httpsig_hyper::HyperSigError::InvalidComponentName(e) => {
            Err((StatusCode::NOT_ACCEPTABLE, e.to_string()).into_response())
        }
        httpsig_hyper::HyperSigError::InvalidComponentParam(e) => {
            Err((StatusCode::NOT_ACCEPTABLE, e.to_string()).into_response())
        }
        httpsig_hyper::HyperSigError::InvalidSignature(e) => {
            Err((StatusCode::UNAUTHORIZED, e.to_string()).into_response())
        }
        httpsig_hyper::HyperSigError::HttpSigError(http_sig_error) => {
            sig_error_to_response(http_sig_error)
        }
    }
}
fn sig_error_to_response(
    e: httpsig_hyper::prelude::HttpSigError,
) -> Result<(), Response<axum::body::Body>> {
    match e {
        HttpSigError::Base64DecodeError(e) => {
            Err((StatusCode::NOT_ACCEPTABLE, e.to_string()).into_response())
        }
        HttpSigError::ParsePrivateKeyError(e) => {
            Err((StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response())
        }
        HttpSigError::ParsePublicKeyError(e) => {
            Err((StatusCode::NOT_ACCEPTABLE, e.to_string()).into_response())
        }
        HttpSigError::ParseSignatureError(e) => {
            Err((StatusCode::NOT_ACCEPTABLE, e.to_string()).into_response())
        }
        HttpSigError::InvalidSignature(e) => {
            Err((StatusCode::NOT_ACCEPTABLE, e.to_string()).into_response())
        }
        HttpSigError::ParseSFVError(e) => {
            Err((StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response())
        }
        HttpSigError::InvalidComponentName(e) => {
            Err((StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response())
        }
        HttpSigError::InvalidComponentParam(e) => {
            Err((StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response())
        }
        HttpSigError::InvalidComponentId(e) => {
            Err((StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response())
        }
        HttpSigError::InvalidComponent(e) => {
            Err((StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response())
        }
        HttpSigError::InvalidSignatureParams(e) => {
            Err((StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response())
        }
        HttpSigError::BuildSignatureHeaderError(e) => {
            Err((StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response())
        }
        HttpSigError::BuildSignatureBaseError(e) => {
            Err((StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response())
        }
        HttpSigError::ExpiredSignatureParams(e) => {
            Err((StatusCode::NOT_ACCEPTABLE, e.to_string()).into_response())
        }
        HttpSigError::NotYetImplemented(e) => {
            Err((StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response())
        }
    }
}
