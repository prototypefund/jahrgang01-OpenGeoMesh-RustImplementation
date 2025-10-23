use ocm_types::{common::ShareType, share::NewShare};
use opencloudmesh::drivers::{
    resources::Resource,
    shares::{SentShareRepo, ShareRepoError},
};
use serde::Serialize;
use serde_json::{Map, Value, json};
use std::{
    collections::HashMap,
    convert::Infallible,
    marker::PhantomData,
    pin::Pin,
    task::{Context, Poll},
};
use tower::Service;

use http::{Request, Response, StatusCode, Uri};
use ogcapi_proxy::{CollectionProxy, CollectionsProxy};

use crate::{protocols::Protocol, resources::ogcapi::CollectionResource};

#[derive(Clone)]
pub struct OpenGeoMesh<R: Resource + Send + Sync, S: 'static + SentShareRepo + Send + Sync> {
    endpoint: Uri,
    collections: CollectionsProxy,
    sent_shares: S,
    res: PhantomData<R>,
}

impl<S> Protocol<S> for OpenGeoMesh<CollectionResource, S>
where
    S: SentShareRepo,
{
    type ResourceType = CollectionResource;

    const IDENTIFIER: &'static str = "opengeomesh";

    fn new(endpoint: Uri, sent_shares: S) -> Self {
        Self {
            endpoint,
            collections: CollectionsProxy::empty(),
            sent_shares,
            res: PhantomData,
        }
    }

    async fn share_resource(
        &mut self,
        resource: &Self::ResourceType,
        provider_id: &opencloudmesh::drivers::shares::ProviderId,
    ) -> Result<ocm_types::share::Protocol, &'static str> {
        let collection_proxy: CollectionProxy =
            CollectionProxy::new(provider_id.as_ref().to_string(), resource.uri().to_string());

        // FIXME handle collisions
        self.collections.insert_collection(collection_proxy).await;

        let properties = OpenGeoMeshProperties {
            uri: String::from(provider_id.to_owned()),
            shared_secret: "dummy".to_string(),
        };

        Ok(ocm_types::share::Protocol {
            name: "multi".to_string(),
            additional_protocols: HashMap::from_iter(
                vec![(Self::IDENTIFIER.to_string(), json!(properties))].into_iter(),
            ),
            ..Default::default()
        })
    }

    fn resource_type(&self) -> ocm_types::discovery::Resource {
        ocm_types::discovery::Resource {
            name: Self::ResourceType::RESOURCE_TYPE.to_owned(),
            share_types: vec![ShareType::User],
            protocols: HashMap::from_iter(vec![(
                Self::IDENTIFIER.to_string(),
                self.endpoint.to_string(),
            )]),
        }
    }
}

impl<S> Service<Request<axum_core::body::Body>> for OpenGeoMesh<CollectionResource, S>
where
    S: SentShareRepo,
{
    type Response = Response<axum_core::body::Body>;

    type Error = Infallible;

    type Future = Pin<Box<dyn Future<Output = Result<Self::Response, Self::Error>> + Send>>;

    fn poll_ready(&mut self, _cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        Poll::Ready(Ok(()))
    }

    fn call(&mut self, mut req: Request<axum_core::body::Body>) -> Self::Future {
        let sent_shares = self.sent_shares.clone();
        // FIXME check token!!
        // FIXME implement read-only shares
        Box::pin(async move {
            let proxy = {
                // Security: Authorization Header needs to be removed before forwarding to resource server
                let token = req.headers_mut().remove("Authorization");
                let token = token.as_ref()
                    .and_then(|v| v.to_str().ok())
                    .and_then(|v| v.strip_prefix("Bearer "));

                let share = get_share(&sent_shares, req.uri()).await.unwrap();
                let Ok(protocol_properties) = get_ogm_properties(&share.0) else {
                    return Ok(Response::builder()
                        .status(StatusCode::BAD_GATEWAY)
                        .body(axum_core::body::Body::empty())
                        .unwrap());
                };

                match token {
                    Some(token) if token != protocol_properties.shared_secret => {
                        return Ok(Response::builder()
                            .status(StatusCode::FORBIDDEN)
                            .body(axum_core::body::Body::empty())
                            .unwrap());
                    }
                    None => {
                        return Ok(Response::builder()
                            .status(StatusCode::UNAUTHORIZED)
                            .body(axum_core::body::Body::empty())
                            .unwrap());
                    }
                    _ => (),
                };

                dbg!(OpenGeoMeshProxy::try_from(&share))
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

            proxy.0.call(req).await
        })
    }
}

#[derive(Debug)]
struct OpenGeoMeshProxy(CollectionProxy);

impl<R: Resource> TryFrom<&(NewShare, R)> for OpenGeoMeshProxy {
    type Error = &'static str;

    fn try_from(value: &(NewShare, R)) -> Result<Self, Self::Error> {
        let properties = get_ogm_properties(&value.0)?;
        Ok(Self(CollectionProxy::new(
            properties.uri,
            value.1.uri().to_string(),
        )))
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
    type Error = &'static str;

    fn try_from(value: &Map<String, Value>) -> Result<Self, Self::Error> {
        Ok(Self {
            uri: value
                .get("uri")
                .and_then(|uri| uri.as_str())
                .ok_or("Missing 'uri' in protocol properties!")?
                .to_owned(),
            shared_secret: value
                .get("sharedSecret")
                .and_then(|shared_secret| shared_secret.as_str())
                .ok_or("Missing 'shared_secret' in protocol properties!")?
                .to_owned(),
        })
    }
}

pub fn get_ogm_properties(share: &NewShare) -> Result<OpenGeoMeshProperties, &'static str> {
    let protocol = "opengeomesh";
    let protocol_properties =
        get_share_protocol(share, protocol).ok_or("Protocol not supported for this share")?;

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
