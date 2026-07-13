use std::{
    pin::Pin, sync::Arc, task::{Context, Poll}
};

use axum::{
    body::Body,
    response::{IntoResponse, Response},
};
use http::{Request, StatusCode, Uri};
use http_body_util::{BodyExt, Full};
use ocm_types::share::SendingServer;
use tower::{Layer, Service};

use super::validate_ocm_http_signature;

#[derive(Clone, Default)]
pub struct OcmSignatureValidationLayer(pub Arc<Uri>);

impl<S> Layer<S> for OcmSignatureValidationLayer {
    type Service = OcmSignatureValidationService<S>;

    fn layer(&self, inner: S) -> Self::Service {
        OcmSignatureValidationService { server_uri: self.0.clone(), inner }
    }
}

#[derive(Clone)]
pub struct OcmSignatureValidationService<S> {
    server_uri: Arc<Uri>,
    inner: S,
}

impl<S> Service<Request<Body>> for OcmSignatureValidationService<S>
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
        let server_uri = (*self.server_uri).clone();

        Box::pin(async move {
            let (parts, body) = request.into_parts();

            let body_bytes = match body.collect().await {
                Ok(body) => body.to_bytes(),
                Err(err) => {
                    return Ok((StatusCode::INTERNAL_SERVER_ERROR, err.to_string()).into_response());
                }
            };

            let mut modified_parts = parts.clone();
            let mut uri_parts = server_uri.into_parts();
            uri_parts.path_and_query = parts.uri.path_and_query().cloned();
            modified_parts.uri = uri_parts.try_into().unwrap();

            // Build request used only for signature validation.
            let validation_request =
                Request::from_parts(modified_parts, Full::new(body_bytes.clone()));

            // FIXME: allow_http_fallback should default to false.
            let key_id = match validate_ocm_http_signature(&validation_request, true).await {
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
