// SPDX-FileCopyrightText: 2026 Matthias Kraus <info@opengeomesh.org>
//
// SPDX-License-Identifier: LGPL-3.0-or-later

//! [Protocol] to share files and folders using [WebDAV](https://datatracker.ietf.org/doc/html/rfc4918).
//! This is the default protocol used by OpenCloudMesh for Filesharing.
use std::{
    collections::HashSet, convert::Infallible, marker::PhantomData, ops::Not, pin::Pin, task::{Context, Poll}
};

use base64::{Engine, prelude::BASE64_STANDARD};

use dav_server::{DavHandler, DavMethodSet, fakels::FakeLs, localfs::LocalFs};
use http::{Request, Response, StatusCode, Uri, header::AUTHORIZATION, uri::InvalidUri};
use http_body_util::BodyExt;
use ocm_types::{
    discovery::Discovery,
    share::{AccessType, NewShare, WebDavPermissions, WebDavProperties},
};
use opencloudmesh::drivers::{
    protocols::{MultiProtocol, Permission, ProtocolError},
    resources::Resource,
    shares::{ProviderId, SentShareRepo},
};
use prefixed_api_key::{PrefixedApiKeyController, rand::rngs::OsRng, sha2::Sha256};
use serde_json::{Value, json};
use tower::Service;

use crate::{protocols::Protocol, resources::fs::FsResource};

use super::ProtocolExt;

const IDENTIFIER: &str = "webdav";

/// Protocol to share files and folders using [WebDAV](https://datatracker.ietf.org/doc/html/rfc4918).
/// This is the default protocol used by OpenCloudMesh for Filesharing.
///
/// Currently only tested with Nextcloud.
#[derive(Clone)]
pub struct Webdav<R> {
    endpoint: Uri,
    res: PhantomData<R>,
    key_controller: PrefixedApiKeyController<OsRng, Sha256>,
}

impl<R> std::fmt::Debug for Webdav<R> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Webdav")
            .field("endpoint", &self.endpoint)
            .field("res", &self.res)
            .finish()
    }
}

impl ProtocolExt for Webdav<FsResource> {}

fn convert_permission(value: &Permission) -> WebDavPermissions {
    match value {
        Permission::Read => WebDavPermissions::Read,
        Permission::Write => WebDavPermissions::Write,
    }
}

impl Webdav<FsResource> {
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

impl Protocol for Webdav<FsResource> {
    fn share_resource(
        &self,
        provider_id: &ProviderId,
        permissions: &HashSet<Permission>,
        receiving_server: &Discovery,
    ) -> Result<MultiProtocol, &'static str> {
        let shared_key = self.key_controller.generate_key();

        let uri = receiving_server
            .resource_types
            .iter()
            .find(|rt| rt.name == FsResource::RESOURCE_TYPE)
            .and_then(|rt| rt.protocols.get(&format!("{}-receive", self.identifier())))
            .and_then(|prefs| {
                dbg!(&prefs);
                dbg!(&self.endpoint);
                match prefs.get("uri") {
                    // provide an absolute URI if requested and possible based on the protocol endpoint
                    Some(Value::String(uri))
                        if uri == "absolute" && self.endpoint.authority().is_some() =>
                    {
                        Some(())
                    }
                    _ => None,
                }
            })
            .map(|_| {
                let mut parts = self.endpoint.clone().into_parts();

                let path_and_query = match parts.path_and_query {
                    Some(ref pq) => {
                        let query = pq.query().map_or(String::new(), |q| format!("&{q}"));
                        format!(
                            "{}/{}{query}",
                            pq.path().trim_end_matches('/'),
                            provider_id.as_ref()
                        )
                    }
                    None => format!("/{}", provider_id.as_ref()),
                };

                parts.path_and_query = path_and_query.try_into().ok();
                Uri::from_parts(parts).unwrap().to_string()
            })
            .unwrap_or_else(|| provider_id.to_owned().into());

        let webdav_properties = WebDavProperties {
            access_types: vec![AccessType::Remote],
            uri,
            shared_secret: Some(format!(
                "{}:{}",
                provider_id.as_ref(),
                shared_key.to_string()
            )),
            refresh_token: None,
            permissions: permissions.iter().map(convert_permission).collect(),
            requirements: vec![],
        };
        Ok(MultiProtocol {
            webdav: Some(webdav_properties),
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
        &[FsResource::RESOURCE_TYPE]
    }

    fn access_properties(&self) -> (String, Value) {
        (
            self.identifier().to_string(),
            Value::String(self.endpoint.to_string()),
        )
    }

    fn resolve_access_properties(
        &self,
        sending_server: &ocm_types::discovery::Discovery,
        new_share: &NewShare,
    ) -> Result<MultiProtocol, ProtocolError> {
        let mut protocol_properties =
            get_webdav_properties(new_share).ok_or(ProtocolError::NotSupported)?;

        protocol_properties.requirements.iter().all(|requirement| {
            match requirement {
                ocm_types::share::ProtocolRequirements::MustUseMfa => false,
                ocm_types::share::ProtocolRequirements::MustExchangeToken => false,
                _ => false
            }
        }).not().then_some(ProtocolError::UnsupportedRequirement);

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
                "{}{}{}",
                sending_server.end_point, protocol_endpoint, protocol_properties.uri
            )
        } else {
            protocol_properties.uri
        };
        Ok(MultiProtocol {
            webdav: Some(protocol_properties),
            ..Default::default()
        })
    }

    fn receive_preferences(&self) -> (String, Value) {
        // request absolute access URIs as these avoid the need to resolve the base endpoint.
        (
            format!("{}-receive", self.identifier()),
            json!({"uri": "absolute"}),
        )
    }
}

fn get_webdav_properties(new_share: &NewShare) -> Option<WebDavProperties> {
    new_share.protocol.webdav.clone()
}

/// [Service] providing access to Sent Shares via the WebDAV protocol for Receiving Servers.
#[derive(Debug, Clone)]
pub struct WebdavProxy<S: SentShareRepo> {
    sent_shares: S,
}

impl<S: SentShareRepo> WebdavProxy<S> {
    pub fn new(sent_shares: S) -> Self {
        Self { sent_shares }
    }
}

impl<S: SentShareRepo<ResourceType = FsResource> + 'static> Service<Request<axum_core::body::Body>>
    for WebdavProxy<S>
{
    type Response = Response<axum_core::body::Body>;

    type Error = Infallible;

    type Future = Pin<Box<dyn Future<Output = Result<Self::Response, Self::Error>> + Send>>;

    fn poll_ready(&mut self, _cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        Poll::Ready(Ok(()))
    }

    fn call(&mut self, req: Request<axum_core::body::Body>) -> Self::Future {
        let sent_shares = self.sent_shares.clone();
        dbg!(&req);
        let (provider_id, token) = match extract_basic_auth(&req) {
            Some((user, token)) => (user, token),
            None => {
                return Box::pin(async {
                    Ok(Response::builder()
                        .status(StatusCode::UNAUTHORIZED)
                        .body(axum_core::body::Body::empty())
                        .unwrap())
                });
            }
        };

        // provider_id is always contained in the secret
        // let provider_id = req
        //     .uri()
        //     .path()
        //     .split('/')
        //     .nth(1)
        //     .and_then(|p| if p.is_empty() { None } else { Some(p) })
        //     .map(|p| p.to_owned())
        //     .unwrap_or(user);

        dbg!(&provider_id, &token);

        Box::pin(async move {
            let proxy = {
                if let Ok(share) = sent_shares.get(&provider_id).await
                    && share
                        .0
                        .protocol
                        .webdav
                        .as_ref()
                        .and_then(|wp| wp.shared_secret.as_ref())
                        .is_some_and(|secret| {
                            secret.split_once(':').unwrap().1 == token.trim_end_matches(':')
                        })
                {
                    WebdavShareProxy::try_from(&share)
                } else {
                    Err(ProtocolError::NotSupported)
                }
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

/// Provides access to one individual share.
#[derive(Clone)]
struct WebdavShareProxy {
    proxy: DavHandler,
    endpoint: String,
    protocol_properties: WebDavProperties,
}

impl TryFrom<&(NewShare, FsResource)> for WebdavShareProxy {
    type Error = ProtocolError;

    fn try_from((share, resource): &(NewShare, FsResource)) -> Result<Self, Self::Error> {
        let fs = match resource {
            FsResource::File(_) => LocalFs::new_file(resource.uri(), false),
            FsResource::Dir(_) => LocalFs::new(resource.uri(), false, false, false),
        };

        let permissions: &Vec<WebDavPermissions> = share
            .protocol
            .webdav
            .as_ref()
            .ok_or(ProtocolError::NotSupported)?
            .permissions
            .as_ref();

        let method_set = if permissions.contains(&WebDavPermissions::Write)
            && permissions.contains(&WebDavPermissions::Read)
        {
            DavMethodSet::WEBDAV_RW
        } else if permissions.contains(&WebDavPermissions::Read) {
            DavMethodSet::WEBDAV_RO
        } else {
            return Err(ProtocolError::InvalidProtocolProperties("".to_string()));
        };

        // Setting the absolut Path here is necessary as links within webdav are otherwise broken
        let endpoint = format!("/dav/{}", &share.protocol.webdav.as_ref().unwrap().uri);
        let proxy = DavHandler::builder()
            .strip_prefix(&endpoint)
            .filesystem(fs)
            .locksystem(FakeLs::new())
            .autoindex(true)
            // Read-Only
            .methods(method_set)
            .build_handler();

        Ok(Self {
            proxy,
            endpoint,
            protocol_properties: share.protocol.webdav.clone().unwrap(),
        })
    }
}

impl Service<Request<axum_core::body::Body>> for WebdavShareProxy {
    type Response = Response<axum_core::body::Body>;

    type Error = Infallible;

    type Future = Pin<Box<dyn Future<Output = Result<Self::Response, Self::Error>> + Send>>;

    fn poll_ready(&mut self, _cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        Poll::Ready(Ok(()))
    }

    fn call(&mut self, req: Request<axum_core::body::Body>) -> Self::Future {
        let dav_handler = self.proxy.clone();

        let uri = format!(
            "{}/{}",
            self.endpoint,
            req.uri()
                .path()
                .trim_start_matches(&format!("/{}", self.protocol_properties.uri))
        )
        .parse()
        .unwrap();

        let (mut parts, body) = req.into_parts();
        parts.uri = uri;
        let req = Request::from_parts(parts, body);

        Box::pin(async move {
            let (parts, body) = dav_handler.handle(req).await.into_parts();
            let body = axum_core::body::Body::from_stream(body.into_data_stream());
            let resp = Response::from_parts(parts, body);
            Ok(resp)
        })
    }
}

fn extract_basic_auth(req: &Request<axum_core::body::Body>) -> Option<(String, String)> {
    req.headers()
        .get(AUTHORIZATION)
        .and_then(|auth| auth.to_str().ok())
        .and_then(|auth| auth.strip_prefix("Basic "))
        .and_then(|b64| BASE64_STANDARD.decode(b64).ok())
        .and_then(|cred| String::from_utf8(cred).ok())
        .inspect(|x| {
            dbg!(x);
        })
        .and_then(|cred| {
            cred.split_once(':')
                .map(|(u, p)| (u.to_owned(), p.to_owned()))
        })
}

#[cfg(test)]
mod tests {
    use std::collections::{HashMap, HashSet};

    use http::Uri;
    use ocm_types::discovery::{Discovery, Resource};
    use opencloudmesh::drivers::protocols::{Permission, Protocol};

    use super::Webdav;

    #[test]
    fn share_absolute_uri() {
        let dav_endpoint = "https://example.org/dav";
        let protocol = Webdav::new(Uri::from_static(dav_endpoint));
        let discovery = Discovery {
            resource_types: vec![Resource {
                name: "file".to_string(),
                share_types: vec![],
                protocols: HashMap::from_iter(vec![
                    protocol.access_properties(),
                    protocol.receive_preferences(),
                ]),
            }],
            ..Default::default()
        };

        let access_details = protocol
            .share_resource(
                &"provider_id".to_string().into(),
                &HashSet::from_iter(vec![Permission::Read]),
                &discovery,
            )
            .unwrap();
        dbg!(&access_details);
        dbg!(&discovery);

        assert!(
            access_details
                .webdav
                .is_some_and(|props| props.uri == format!("{dav_endpoint}/provider_id"))
        );
    }
}
