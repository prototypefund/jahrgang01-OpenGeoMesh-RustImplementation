// SPDX-FileCopyrightText: 2026 Matthias Kraus <info@opengeomesh.org>
//
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Share access to geo data.

use hyper_rustls::HttpsConnectorBuilder;
use hyper_util::client::legacy::Client;
use ocm_types::{discovery::Discovery, share::NewShare};
use opencloudmesh::drivers::{
    protocols::{MultiProtocol, Permission, ProtocolError, get_share_protocol},
    resources::Resource,
    shares::{SentShareRepo, ShareRepoError},
};
use prefixed_api_key::{PrefixedApiKeyController, rand::rngs::OsRng, sha2::Sha256};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::{
    collections::{HashMap, HashSet},
    convert::Infallible,
    marker::PhantomData,
    pin::Pin,
    task::{Context, Poll},
};
use tower::Service;

use http::{Method, Request, Response, StatusCode, Uri, uri::InvalidUri};
use ogcapi_proxy::CollectionProxy;

use crate::{protocols::Protocol, protocols::ProtocolExt, resources::ogcapi::CollectionResource};

const IDENTIFIER: &str = "opengeomesh";

/// Protocol to share geo data between OCM Servers.
#[derive(Clone, Debug)]
pub struct OpenGeoMesh<R: Resource + Send + Sync> {
    endpoint: Uri,
    res: PhantomData<R>,
    key_controller: PrefixedApiKeyController<OsRng, Sha256>,
}

impl ProtocolExt for OpenGeoMesh<CollectionResource> {}

impl OpenGeoMesh<CollectionResource> {
    pub fn new(endpoint: Uri) -> Self {
        Self {
            endpoint,
            res: PhantomData,
            key_controller: PrefixedApiKeyController::configure()
                .prefix("ogm".to_string())
                .default_lengths()
                .seam_defaults()
                .rng_osrng()
                .finalize()
                .expect("Failed to setup PrefixedApiKeyController"),
        }
    }
}

impl Protocol for OpenGeoMesh<CollectionResource> {
    fn share_resource(
        &self,
        provider_id: &opencloudmesh::drivers::shares::ProviderId,
        permissions: &HashSet<Permission>,
        _receiving_server: &Discovery,
    ) -> Result<MultiProtocol, &'static str> {
        let shared_key = self.key_controller.generate_key();
        let properties = OpenGeoMeshProperties {
            uri: String::from(provider_id.to_owned()),
            shared_secret: shared_key.to_string(),
            permissions: permissions.clone(),
        };

        Ok(MultiProtocol {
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

    fn identifier(&self) -> &'static str {
        IDENTIFIER
    }

    fn supported_resource_types(&self) -> &[&str] {
        &[CollectionResource::RESOURCE_TYPE]
    }

    fn access_properties(&self) -> (String, Value) {
        (
            self.identifier().to_string(),
            Value::String(self.endpoint.to_string()),
        )
    }

    fn resolve_access_properties(
        &self,
        sending_server: &Discovery,
        new_share: &NewShare,
    ) -> Result<MultiProtocol, ProtocolError> {
        let mut protocol_properties = get_ogm_properties(new_share)?;
        protocol_properties.uri = if protocol_properties
            .uri
            .parse::<Uri>()
            .map_err(|e: InvalidUri| ProtocolError::InvalidProtocolProperties(e.to_string()))?
            .scheme()
            .is_none()
        {
            let protocol_endpoint = self.resolve_protocol_endpoint(sending_server)?;
            // TODO proper url concatenation
            format!(
                "{}{}/{}",
                sending_server.end_point, protocol_endpoint, protocol_properties.uri
            )
        } else {
            protocol_properties.uri
        };
        Ok(MultiProtocol {
            additional_protocols: HashMap::from_iter([(
                self.identifier().to_string(),
                serde_json::to_value(protocol_properties).unwrap(),
            )]),
            ..Default::default()
        })
    }
}

/// This [Service] provides access to Sent Shares via the [OpenGeoMesh] protocol for Receiving Servers.
#[derive(Debug, Clone)]
pub struct OpenGeoMeshProxy<S: SentShareRepo> {
    sent_shares: S,
}

impl<S: SentShareRepo> OpenGeoMeshProxy<S> {
    pub fn new(sent_shares: S) -> Self {
        Self { sent_shares }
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
                    return Box::pin(async {
                        Ok(Response::builder()
                            .status(StatusCode::FORBIDDEN)
                            .body(axum_core::body::Body::empty())
                            .unwrap())
                    });
                }
                None => {
                    return Box::pin(async {
                        Ok(Response::builder()
                            .status(StatusCode::UNAUTHORIZED)
                            .body(axum_core::body::Body::empty())
                            .unwrap())
                    });
                }
                _ => (),
            };

            match req.method() {
                &Method::OPTIONS | &Method::GET | &Method::HEAD
                    if self
                        .protocol_properties
                        .permissions
                        .contains(&Permission::Read) => {}
                &Method::OPTIONS
                | &Method::PUT
                | &Method::POST
                | &Method::PATCH
                | &Method::DELETE
                    if self
                        .protocol_properties
                        .permissions
                        .contains(&Permission::Write) => {}
                _ => {
                    return Box::pin(async {
                        Ok(Response::builder()
                            .status(StatusCode::FORBIDDEN)
                            .body(axum_core::body::Body::empty())
                            .unwrap())
                    });
                }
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
        let connector = HttpsConnectorBuilder::new()
            .with_webpki_roots()
            .https_or_http()
            .enable_http1()
            .enable_http2()
            .build();

        let client = Client::builder(hyper_util::rt::TokioExecutor::new())
            .pool_idle_timeout(std::time::Duration::from_secs(60))
            .pool_max_idle_per_host(32)
            .retry_canceled_requests(true)
            .set_host(true)
            .build(connector);

        Ok(Self {
            proxy: CollectionProxy::new_with_client(
                protocol_properties.uri.clone(),
                value.1.uri().to_string(),
                client,
            ),
            protocol_properties,
        })
    }
}

/// Details necessary to access a remote OpenGeoMesh share.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
    /// The permissions granted to the sharee
    pub permissions: HashSet<Permission>,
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
                    "Missing 'permissions' in protocol properties!".to_string(),
                ))?
                .to_owned(),
            permissions: value
                .get("permissions")
                .and_then(|permissions| permissions.as_array())
                .ok_or(ProtocolError::InvalidProtocolProperties(
                    "Missing 'permissions' in protocol properties!".to_string(),
                ))?
                .iter()
                .filter_map(|v| Permission::deserialize(v).ok())
                .collect(),
        })
    }
}

impl TryFrom<&HashMap<String, Value>> for OpenGeoMeshProperties {
    type Error = ProtocolError;

    fn try_from(value: &HashMap<String, Value>) -> Result<Self, Self::Error> {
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
            permissions: value
                .get("permissions")
                .and_then(|permissions| permissions.as_array())
                .ok_or(ProtocolError::InvalidProtocolProperties(
                    "Missing 'shared_secret' in protocol properties!".to_string(),
                ))?
                .iter()
                .filter_map(|v| Permission::deserialize(v).ok())
                .collect(),
        })
    }
}

fn get_ogm_properties(share: &NewShare) -> Result<OpenGeoMeshProperties, ProtocolError> {
    let protocol_properties =
        get_share_protocol(share, IDENTIFIER).ok_or(ProtocolError::NotSupported)?;

    protocol_properties.try_into()
}

async fn get_share<S: SentShareRepo>(
    sent_shares: &S,
    uri: &Uri,
) -> Result<(NewShare, S::ResourceType), ShareRepoError> {
    let provider_id = uri
        .path()
        .split('/')
        .nth(1)
        .ok_or(ShareRepoError::NotFound)?;

    sent_shares.get(provider_id).await
}
