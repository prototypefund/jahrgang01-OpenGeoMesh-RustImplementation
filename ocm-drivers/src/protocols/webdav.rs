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
use http::{Request, Response, Uri};
use http_body_util::BodyExt;
use ocm_types::{
    common::ShareType,
    share::{WebDavPermissions, WebDavProperties},
};
use opencloudmesh::drivers::{
    resources::Resource,
    shares::{ProviderId, SentShareRepo},
};
use tower::Service;

use crate::{protocols::Protocol, resources::fs::FsResource};

#[derive(Clone)]
pub struct Webdav<R, S>
where
    S: SentShareRepo,
{
    endpoint: Uri,
    sent_shares: S,
    share_servers: Arc<RwLock<HashMap<ProviderId, DavHandler>>>,
    res: PhantomData<R>,
}

impl<R, S: SentShareRepo> std::fmt::Debug for Webdav<R, S> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Webdav")
            .field("endpoint", &self.endpoint)
            .field("sent_shares", &self.sent_shares)
            .field("res", &self.res)
            .finish()
    }
}

impl<S> Protocol<S> for Webdav<FsResource, S>
where
    S: SentShareRepo,
{
    type ResourceType = FsResource;

    const IDENTIFIER: &'static str = "webdav";

    fn new(endpoint: Uri, sent_shares: S) -> Self {
        Self {
            endpoint,
            sent_shares,
            share_servers: Arc::new(RwLock::new(HashMap::new())),
            res: PhantomData,
        }
    }

    fn share_resource(
        &mut self,
        resource: &FsResource,
        provider_id: &ProviderId,
    ) -> Result<ocm_types::share::Protocol, &'static str> {
        let fs = match resource {
            FsResource::File(_) => LocalFs::new_file(resource.uri(), false),
            FsResource::Dir(_) => LocalFs::new(resource.uri(), false, false, false),
        };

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

impl<S> Service<Request<axum_core::body::Body>> for Webdav<FsResource, S>
where
    S: SentShareRepo,
{
    type Response = Response<axum_core::body::Body>;

    type Error = Infallible;

    type Future = Pin<Box<dyn Future<Output = Result<Self::Response, Self::Error>> + Send>>;

    fn poll_ready(&mut self, _cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        Poll::Ready(Ok(()))
    }

    fn call(&mut self, req: Request<axum_core::body::Body>) -> Self::Future {
        let path = req.uri().path().trim_start_matches('/');
        let (provider_id, _) = path.split_once('/').unwrap_or((path, "/"));

        #[cfg(feature = "nextcloud-hacks")]
        let provider_id = extract_provider_id_from_basic_auth_secret(&req, provider_id);

        let this = self.clone();
        let provider_id = provider_id.to_owned().into();
        let servers = this
            .share_servers
            .read()
            .expect("Failed to get share servers lock");
        let dav_handler = servers.get(&provider_id);
        if let Some(dav_handler) = dav_handler {
            dbg!("Found the handler");
            let dav_handler = dav_handler.clone();
            // TODO use original uri instead
            let uri = format!(
                "{}/{}{}",
                self.endpoint,
                provider_id.as_ref(),
                req.uri().path().trim_start_matches(provider_id.as_ref())
            )
            .parse()
            .unwrap();
            let (mut parts, body) = req.into_parts();
            parts.uri = uri;
            let req = Request::from_parts(parts, body);
            dbg!(&req);

            Box::pin(async move {
                let (parts, body) = dav_handler.handle(req).await.into_parts();
                let body = axum_core::body::Body::from_stream(body.into_data_stream());
                let resp = Response::from_parts(parts, body);
                dbg!(&resp);
                Ok(resp)
            })
        } else {
            Box::pin(async {
                Ok(Response::builder()
                    .status(404)
                    .body(axum_core::body::Body::empty())
                    .unwrap())
            })
        }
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
