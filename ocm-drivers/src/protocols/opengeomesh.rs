use ocm_types::{
    common::ShareType,
    error::{Error, ValidationError},
    share::NewShare,
};
use opencloudmesh::drivers::{
    resources::Resource,
    shares::{SentShareRepo, ShareRepoError},
};
use serde::Serialize;
use serde_json::{Map, Value, json};
use std::{
    any::Any, collections::HashMap, convert::Infallible, marker::PhantomData, pin::Pin, task::{Context, Poll}
};
use tower::Service;

use http::{Request, Response, StatusCode, Uri};
use ogcapi_proxy::CollectionProxy;

use crate::{protocols::Protocol, resources::ogcapi::CollectionResource};

const IDENTIFIER: &str = "opengeomesh";

#[derive(Clone, Debug)]
pub struct OpenGeoMesh<R: Resource + Send + Sync> {
    endpoint: Uri,
    res: PhantomData<R>,
}

impl<R: Resource> OpenGeoMesh<R> {
    fn supported_resource_types(&self) -> &str {
        R::RESOURCE_TYPE
    }

} 

pub enum ProtocolError {
    /// Protocol not supported for this share
    NotSupported,
    InvalidProtocolProperties(String),
}

impl From<ProtocolError> for ocm_types::error::Error {
    fn from(value: ProtocolError) -> Self {
        match value {
            ProtocolError::NotSupported => Error {
                message: "SHARE_PROTOCOL_UNSUPPORTED".to_string(),
                validation_errors: vec![ValidationError {
                    name: None,
                    message: Some("Protocol not suppored for this share".to_string()),
                }],
            },
            ProtocolError::InvalidProtocolProperties(e) => Error {
                message: "INVALID_SHARE_PROTOCOL".to_string(),
                validation_errors: vec![ValidationError {
                    name: None,
                    message: Some(e),
                }],
            },
        }
    }
}

impl Protocol for OpenGeoMesh<CollectionResource> {

    fn new(endpoint: Uri) -> Self {
        Self {
            endpoint,
            res: PhantomData,
        }
    }

    fn share_resource(
        &self,
        provider_id: &opencloudmesh::drivers::shares::ProviderId,
    ) -> Result<ocm_types::share::Protocol, &'static str> {
        let properties = OpenGeoMeshProperties {
            uri: String::from(provider_id.to_owned()),
            shared_secret: "dummy".to_string(),
        };

        Ok(ocm_types::share::Protocol {
            name: "multi".to_string(),
            additional_protocols: HashMap::from_iter(vec![(
                IDENTIFIER.to_string(),
                json!(properties),
            )]),
            ..Default::default()
        })
    }

    fn endpoint(&self) -> &Uri {
        &self.endpoint
    }

    fn identifier(&self) -> &'static str
    {
        IDENTIFIER
    }
}

#[derive(Debug, Clone)]
pub struct OpenGeoMeshProxy<S: SentShareRepo>{
    sent_shares: S
}

impl<S: SentShareRepo> OpenGeoMeshProxy<S> {
    pub fn new(sent_shares: S) -> Self {
        Self{sent_shares}
    }
}

impl<S: SentShareRepo + 'static> Service<Request<axum_core::body::Body>> for OpenGeoMeshProxy<S> {
    type Response = Response<axum_core::body::Body>;

    type Error = Infallible;

    type Future = Pin<Box<dyn Future<Output = Result<Self::Response, Self::Error>> + Send>>;

    fn poll_ready(&mut self, _cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        Poll::Ready(Ok(()))
    }

    fn call(&mut self, req: Request<axum_core::body::Body>) -> Self::Future {
        let sent_shares = self.sent_shares.clone();
        Box::pin(async move {
            let proxy = {
                let share = get_share(&sent_shares, req.uri()).await.unwrap();
                OpenGeoMeshShareProxy::try_from(&share)
            };

            let Ok(mut proxy) = proxy else {
                let error_body: axum_core::body::Body =
                    serde_json::to_vec(&ocm_types::error::Error {
                        message: "INVALID_SHARE".to_string(),
                        validation_errors: vec![],
                    })
                    .unwrap()
                    .into();
                return Ok(Response::builder()
                    .status(StatusCode::INTERNAL_SERVER_ERROR)
                    .body(error_body)
                    .unwrap());
            };

            proxy.call(req).await
        })
    }
}

impl Service<Request<axum_core::body::Body>> for OpenGeoMeshShareProxy {
    type Response = Response<axum_core::body::Body>;

    type Error = Infallible;

    type Future = Pin<Box<dyn Future<Output = Result<Self::Response, Self::Error>> + Send>>;

    fn poll_ready(&mut self, _cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        Poll::Ready(Ok(()))
    }

    fn call(&mut self, mut req: Request<axum_core::body::Body>) -> Self::Future {
        {
            // Security: Authorization Header needs to be removed before forwarding to resource server
            let token = req.headers_mut().remove("Authorization");
            let token = token
                .as_ref()
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.strip_prefix("Bearer "));

            match token {
                Some(token) if token != self.protocol_properties.shared_secret => {
                    return Box::pin(async {Ok(Response::builder()
                        .status(StatusCode::FORBIDDEN)
                        .body(axum_core::body::Body::empty())
                        .unwrap())});
                }
                None => {
                    return Box::pin(async {Ok(Response::builder()
                        .status(StatusCode::UNAUTHORIZED)
                        .body(axum_core::body::Body::empty())
                        .unwrap())});
                }
                _ => (),
            };
        };
        let mut proxy = self.proxy.clone();
        // FIXME implement read-only shares
        Box::pin(async move { proxy.call(req).await })
    }
}

#[derive(Debug, Clone)]
struct OpenGeoMeshShareProxy {
    proxy: CollectionProxy,
    protocol_properties: OpenGeoMeshProperties,
}

impl<R: Resource> TryFrom<&(NewShare, R)> for OpenGeoMeshShareProxy {
    type Error = ProtocolError;

    fn try_from(value: &(NewShare, R)) -> Result<Self, Self::Error> {
        let protocol_properties = get_ogm_properties(&value.0)?;
        Ok(Self {
            proxy: CollectionProxy::new(protocol_properties.uri.clone(), value.1.uri().to_string()),
            protocol_properties,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenGeoMeshProperties {
    /// An URI to access the remote resource. The URI SHOULD be
    /// relative,
    /// such as a key or a UUID, in which case the prefix exposed by the
    /// `/.well-known/ocm` endpoint MUST be used to access the resource,
    /// or it MAY be absolute, including a hostname. The latter is NOT
    /// recommended because of security concerns.
    /// In all cases, for a `ogcapi` resource, the composed URI acts
    /// as the root path, such that other apis located within SHOULD
    /// be accessible by appending their relative path to that URI.
    pub uri: String,
    /// An secret to be used to access the resource, such
    /// as a bearer token.     
    /// #[serde(skip_serializing_if = "Option::is_none", default)]
    pub shared_secret: String,
}

impl TryFrom<&Map<String, Value>> for OpenGeoMeshProperties {
    type Error = ProtocolError;

    fn try_from(value: &Map<String, Value>) -> Result<Self, Self::Error> {
        Ok(Self {
            uri: value
                .get("uri")
                .and_then(|uri| uri.as_str())
                .ok_or(ProtocolError::InvalidProtocolProperties(
                    "Missing 'uri' in protocol properties!".to_string(),
                ))?
                .to_owned(),
            shared_secret: value
                .get("sharedSecret")
                .and_then(|shared_secret| shared_secret.as_str())
                .ok_or(ProtocolError::InvalidProtocolProperties(
                    "Missing 'shared_secret' in protocol properties!".to_string(),
                ))?
                .to_owned(),
        })
    }
}

pub fn get_ogm_properties(share: &NewShare) -> Result<OpenGeoMeshProperties, ProtocolError> {
    let protocol_properties =
        get_share_protocol(share, IDENTIFIER).ok_or(ProtocolError::NotSupported)?;

    protocol_properties.try_into()
}

// FIXME move this to ocm-types
fn get_share_protocol<'a>(
    share: &'a NewShare,
    protocol: &'static str,
) -> Option<&'a serde_json::Map<String, serde_json::Value>> {
    // Allow reading legacy protocol options for backward compatibility
    #[allow(deprecated)]
    let protocol_properties = if share.protocol.name == "multi" {
        share
            .protocol
            .additional_protocols
            .get(protocol)
            .and_then(|p| p.as_object())
    } else if share.protocol.name == protocol
        && let Some(ref options) = share.protocol.options
    {
        Some(options)
    } else {
        None
    };
    protocol_properties
}

async fn get_share<S: SentShareRepo>(
    sent_shares: &S,
    uri: &Uri,
) -> Result<(NewShare, impl Resource), ShareRepoError> {
    let provider_id = uri
        .path()
        .split('/')
        .nth(1)
        .ok_or(ShareRepoError::NotFound)?;

    sent_shares.get(provider_id).await
}
