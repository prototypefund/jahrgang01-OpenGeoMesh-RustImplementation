use std::{
    collections::HashMap,
    convert::Infallible,
    marker::PhantomData,
    pin::Pin,
    sync::{Arc, RwLock},
    task::{Context, Poll},
};

#[cfg(feature = "nextcloud-hacks")]
use base64::{Engine, prelude::BASE64_STANDARD};
#[cfg(feature = "nextcloud-hacks")]
use http::header::AUTHORIZATION;

use dav_server::{DavHandler, DavMethodSet, fakels::FakeLs, localfs::LocalFs};
use http::{uri::InvalidUri, Request, Response, Uri};
use http_body_util::BodyExt;
use ocm_types::share::{NewShare, WebDavPermissions, WebDavProperties};
use opencloudmesh::drivers::{
    protocols::{MultiProtocolProperties, ProtocolError},
    resources::Resource,
    shares::ProviderId,
};
use tower::Service;

use crate::{protocols::Protocol, resources::fs::FsResource};

use super::ProtocolExt;

const IDENTIFIER: &str = "webdav";

#[derive(Clone)]
pub struct Webdav<R> {
    endpoint: Uri,
    share_servers: Arc<RwLock<HashMap<ProviderId, DavHandler>>>,
    res: PhantomData<R>,
}

impl<R> std::fmt::Debug for Webdav<R> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Webdav")
            .field("endpoint", &self.endpoint)
            .field("res", &self.res)
            .finish()
    }
}

impl ProtocolExt for Webdav<FsResource>{}

impl Protocol for Webdav<FsResource> {
    fn new(endpoint: Uri) -> Self {
        Self {
            endpoint,
            share_servers: Arc::new(RwLock::new(HashMap::new())),
            res: PhantomData,
        }
    }

    fn share_resource(
        &self,
        // resource: &FsResource,
        provider_id: &ProviderId,
    ) -> Result<ocm_types::share::Protocol, &'static str> {
        // let fs = match resource {
        //     FsResource::File(_) => LocalFs::new_file(resource.uri(), false),
        //     FsResource::Dir(_) => LocalFs::new(resource.uri(), false, false, false),
        // };
        todo!("Refactor this function to a From<Resource> impl");
        let fs = LocalFs::new(".", false, false, false);

        let dav_server = DavHandler::builder()
            .strip_prefix(format!("{}/{}", self.endpoint, provider_id.as_ref()))
            .filesystem(fs)
            .locksystem(FakeLs::new())
            .autoindex(true)
            // Read-Only
            .methods(DavMethodSet::WEBDAV_RO)
            .build_handler();

        // FIXME handle collisions
        self.share_servers
            .write()
            .map_err(|_| "failed to get write lock on protocol shares")?
            .insert(provider_id.to_owned(), dav_server);

        let webdav_properties = WebDavProperties {
            uri: provider_id.to_owned().into(),
            // FIXME
            shared_secret: Some(format!("{}:dummy", provider_id.as_ref())),
            permissions: vec![WebDavPermissions::Read],
            requirements: vec![],
        };
        Ok(ocm_types::share::Protocol {
            name: "multi".to_string(),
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

    fn resolve_client_properties(
        &self,
        sending_server: &ocm_types::discovery::Discovery,
        new_share: &NewShare,
    ) -> Result<MultiProtocolProperties, ProtocolError> {
        let mut protocol_properties =
            get_webdav_properties(new_share).ok_or(ProtocolError::NotSupported)?;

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
        Ok(MultiProtocolProperties {
            webdav: Some(protocol_properties),
            ..Default::default()
        })
    }

    fn supported_resource_types(&self) -> &[&str] {
        &[FsResource::RESOURCE_TYPE]
    }
}

fn get_webdav_properties(new_share: &NewShare) -> Option<WebDavProperties> {
    new_share.protocol.webdav.clone()
}

#[derive(Clone)]
struct WebdavProxy {
    proxy: DavHandler,
}

impl TryFrom<(Webdav<FsResource>, NewShare, FsResource)> for WebdavProxy {
    type Error = ProtocolError;

    fn try_from(
        (protocol, share, resource): (Webdav<FsResource>, NewShare, FsResource),
    ) -> Result<Self, Self::Error> {
        let fs = match resource {
            FsResource::File(_) => LocalFs::new_file(resource.uri(), false),
            FsResource::Dir(_) => LocalFs::new(resource.uri(), false, false, false),
        };
        let proxy = DavHandler::builder()
            .strip_prefix(format!("{}/{}", protocol.endpoint, share.provider_id))
            .filesystem(fs)
            .locksystem(FakeLs::new())
            .autoindex(true)
            // Read-Only
            .methods(DavMethodSet::WEBDAV_RO)
            .build_handler();

        Ok(Self { proxy })
    }
}

impl Service<Request<axum_core::body::Body>> for WebdavProxy {
    type Response = Response<axum_core::body::Body>;

    type Error = Infallible;

    type Future = Pin<Box<dyn Future<Output = Result<Self::Response, Self::Error>> + Send>>;

    fn poll_ready(&mut self, _cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        Poll::Ready(Ok(()))
    }

    fn call(&mut self, req: Request<axum_core::body::Body>) -> Self::Future {
        // let path = req.uri().path().trim_start_matches('/');
        // let (provider_id, _) = path.split_once('/').unwrap_or((path, "/"));

        #[cfg(feature = "nextcloud-hacks")]
        let provider_id = extract_provider_id_from_basic_auth_secret(&req, provider_id);

        let dav_handler = self.proxy.clone();

        // TODO use original uri instead
        // let uri = format!(
        //     "{}/{}{}",
        //     self.endpoint,
        //     provider_id.as_ref(),
        //     req.uri().path().trim_start_matches(provider_id.as_ref())
        // )
        // .parse()
        // .unwrap();

        // let (mut parts, body) = req.into_parts();
        // parts.uri = uri;
        // let req = Request::from_parts(parts, body);
        dbg!(&req);

        Box::pin(async move {
            let (parts, body) = dav_handler.handle(req).await.into_parts();
            let body = axum_core::body::Body::from_stream(body.into_data_stream());
            let resp = Response::from_parts(parts, body);
            dbg!(&resp);
            Ok(resp)
        })
    }
}

#[cfg(feature = "nextcloud-hacks")]
fn extract_provider_id_from_basic_auth_secret(
    req: &Request<axum_core::body::Body>,
    provider_id: &str,
) -> String {
    req.headers()
        .get(AUTHORIZATION)
        .and_then(|auth| auth.to_str().ok())
        .and_then(|auth| auth.strip_prefix("Basic "))
        .and_then(|b64| BASE64_STANDARD.decode(b64).ok())
        .and_then(|cred| String::from_utf8(cred).ok())
        .and_then(|cred| cred.split_once(':').map(|(u, _)| u.to_owned()))
        .unwrap_or(provider_id.to_owned())
}
