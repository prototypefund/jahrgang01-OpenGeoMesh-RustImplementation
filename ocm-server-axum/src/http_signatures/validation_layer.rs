use std::{
    pin::Pin,
    str::FromStr,
    sync::Arc,
    task::{Context, Poll},
};

use axum::{
    body::{Body, Bytes},
    response::{IntoResponse, Response},
};
use http::{
    Request, StatusCode, Uri,
    header::HOST,
    uri::{Authority, Scheme},
};
use http_body_util::{BodyExt, Full};
use httpsig_hyper::HyperSigResult;
use httpsig_hyper::prelude::message_component::HttpMessageComponentId;
use httpsig_hyper::{
    ContentDigest, ContentDigestType, HyperSigError, MessageSignature, MessageSignatureReq,
    prelude::{HttpSigError, PublicKey},
};
use ocm_types::share::SendingServer;
use opencloudmesh::common::HttpClient;
use tower::{Layer, Service};

use super::{COVERED_COMPONENTS, key_resolver};

#[derive(Clone)]
pub struct OcmSignatureValidationLayer<C: HttpClient> {
    scheme: Arc<Scheme>,
    http_client: C,
}

impl<C: HttpClient> OcmSignatureValidationLayer<C> {
    pub fn new(scheme: Arc<Scheme>, http_client: C) -> Self {
        Self {
            scheme,
            http_client,
        }
    }
}

impl<S, C: HttpClient + Clone> Layer<S> for OcmSignatureValidationLayer<C> {
    type Service = OcmSignatureValidationService<S, C>;

    fn layer(&self, inner: S) -> Self::Service {
        OcmSignatureValidationService {
            scheme: self.scheme.clone(),
            http_client: self.http_client.clone(),
            inner,
        }
    }
}

#[derive(Clone)]
pub struct OcmSignatureValidationService<S, C> {
    scheme: Arc<Scheme>,
    http_client: C,
    inner: S,
}

trait EffectiveUri {
    fn set_effective_uri(self, scheme: &Scheme) -> Self;
}

impl EffectiveUri for http::request::Parts {
    fn set_effective_uri(mut self, scheme: &Scheme) -> Self {
        if self.uri.host().is_none()
            && let Some(host) = self.headers.get(HOST)
        {
            let mut parts = self.uri.into_parts();
            parts.scheme = Some(parts.scheme.unwrap_or(scheme.clone()));
            let host = host.to_str().ok();
            parts.authority = host.and_then(|host| Authority::from_str(host).ok());
            let effective_uri: Uri = parts.try_into().unwrap();
            self.uri = effective_uri;
        }
        self
    }
}

impl<S, C: HttpClient + Clone + Send + Sync + 'static> Service<Request<Body>>
    for OcmSignatureValidationService<S, C>
where
    S: Service<Request<Body>, Response = Response> + Clone + Send + 'static,
    S::Future: Send + 'static,
    S::Error: Into<Box<dyn std::error::Error + Send + Sync>>,
{
    type Response = Response;
    type Error = S::Error;
    type Future = Pin<Box<dyn Future<Output = Result<Self::Response, Self::Error>> + Send>>;

    fn poll_ready(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        self.inner.poll_ready(cx)
    }

    fn call(&mut self, request: Request<Body>) -> Self::Future {
        let mut inner = self.inner.clone();
        let scheme = (*self.scheme).clone();
        let http_client = self.http_client.clone();

        Box::pin(async move {
            let (parts, body) = request.into_parts();

            let body_bytes = match body.collect().await {
                Ok(body) => body.to_bytes(),
                Err(err) => {
                    return Ok((StatusCode::INTERNAL_SERVER_ERROR, err.to_string()).into_response());
                }
            };

            let modified_parts = parts.clone().set_effective_uri(&scheme);

            let body_bytes = match validate_digest_header(&parts, body_bytes).await {
                Ok(value) => value,
                Err(value) => return Ok(value),
            };

            let validation_request =
                Request::from_parts(modified_parts, Full::new(body_bytes.clone()));

            // FIXME: allow_http_fallback should default to false.
            let key_id = match validate_ocm_http_signature(&validation_request, &http_client).await
            {
                Ok(key_id) => key_id,
                Err(response) => return Ok(response),
            };

            let sending_server =
                SendingServer::from(Uri::try_from(key_id).unwrap().authority().unwrap().as_str());

            let mut request = Request::from_parts(parts, Body::from(body_bytes));

            request.extensions_mut().insert(sending_server);

            inner.call(request).await
        })
    }
}

async fn validate_digest_header(
    parts: &http::request::Parts,
    body_bytes: Bytes,
) -> Result<Bytes, http::Response<Body>> {
    let (digest_type, digest) = match parts
        .headers
        .get("content-digest")
        .and_then(|digest_header| digest_header.to_str().ok())
        .and_then(|digest_header_str| digest_header_str.split_once("="))
    {
        Some((t, d)) => (t, d),
        None => {
            return Err((
                StatusCode::UNAUTHORIZED,
                "Missing Content-Digest header".to_string(),
            )
                .into_response());
        }
    };
    let content_digest_type = match ContentDigestType::from_str(digest_type) {
        Ok(d) => d,
        Err(_) => {
            return Err((
                StatusCode::UNAUTHORIZED,
                format!("Unsupported Content-Digest Type: '{digest_type}'"),
            )
                .into_response());
        }
    };
    let full_body = Full::new(body_bytes);
    let (body_bytes, reconstructed_digest): (Bytes, String) = full_body
        .into_bytes_with_digest(&content_digest_type)
        .await
        .map_err(|_| ())
        .unwrap();

    if digest.trim_matches(':') != reconstructed_digest {
        return Err((StatusCode::UNAUTHORIZED, "Invalid digest".to_string()).into_response());
    };

    Ok(body_bytes)
}

async fn validate_ocm_http_signature<B>(
    req: &Request<B>,
    http_client: &impl HttpClient,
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
            // check if there is exactly one signature for which the public key can be resolved
            // using OCM discovery and where the signature is valid
            for signature in signatures {
                if signature.0 == "ocm" {
                    if !signature_found {
                        signature_found = true;
                        let (_algorithm_name, key_id) = signature.1;
                        let key_id = key_id.unwrap();

                        let public_key =
                            match key_resolver::try_discover_public_key(&key_id, http_client).await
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
    if !COVERED_COMPONENTS.iter().all(|&component| {
        signature_params_ocm
            .covered_components
            .contains(&HttpMessageComponentId::try_from(component).unwrap())
    }) {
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
