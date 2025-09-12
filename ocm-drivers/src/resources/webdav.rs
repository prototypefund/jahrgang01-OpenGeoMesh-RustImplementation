use std::{
    collections::HashMap,
    convert::Infallible,
    marker::PhantomData,
    pin::Pin,
    sync::{Arc, RwLock},
    task::{Context, Poll},
};

use dav_server::{fakels::FakeLs, localfs::LocalFs, DavHandler, DavMethodSet};
use http::{Request, Response, Uri};
use http_body_util::BodyExt;
use ocm_types::share::{WebDavPermissions, WebDavProperties};
use opencloudmesh::drivers::shares::ProviderId;
use tower::Service;

use super::{Resource, fs::FsResource};

pub trait Protocol<R: Resource>: Clone + Send + Sync {
    fn new(endpoint: Uri) -> Self;
    fn share_resource(
        &mut self,
        resource: &R,
        provider_id: &ProviderId,
    ) -> Result<ocm_types::share::Protocol, &'static str>;
}

#[derive(Clone)]
pub struct Webdav<R> {
    endpoint: Uri,
    share_servers: Arc<RwLock<HashMap<ProviderId, DavHandler>>>,
    res: PhantomData<R>,
}

impl Protocol<FsResource> for Webdav<FsResource> {
    fn new(endpoint: Uri) -> Self {
        Self {
            endpoint,
            share_servers: Arc::new(RwLock::new(HashMap::new())),
            res: PhantomData,
        }
    }

    fn share_resource(
        &mut self,
        resource: &FsResource,
        provider_id: &ProviderId,
    ) -> Result<ocm_types::share::Protocol, &'static str> {
        let fs = match resource.resource_type() {
           "file" => LocalFs::new_file(resource.uri(), false),
           "folder" => LocalFs::new(resource.uri(), false, false, false),
            _ => Err("Unsupported Resource Type")?,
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
            // FIXME absolute uri
            uri: format!("{}/{}", self.endpoint, provider_id.as_ref()),
            shared_secret: None,
            permissions: vec![WebDavPermissions::Read],
            requirements: vec![],
        };
        Ok(ocm_types::share::Protocol {
            name: "multi".to_string(),
            webdav: Some(webdav_properties),
            ..Default::default()
        })
    }
}

impl Service<Request<axum_core::body::Body>> for Webdav<FsResource>
{
    type Response = Response<axum_core::body::Body>;

    type Error = Infallible;

    type Future = Pin<Box<dyn Future<Output = Result<Self::Response, Self::Error>> + Send>>;

    fn poll_ready(&mut self, _cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        Poll::Ready(Ok(()))
    }

    fn call(&mut self, req: Request<axum_core::body::Body>) -> Self::Future {
        let path = req.uri().path().trim_start_matches('/');
        let (provider_id, path) = path.split_once('/').unwrap_or((path, "/"));
        let this = self.clone();
        // if let Some(provider_id) = provider_id {
            let provider_id = provider_id.to_owned().into();
            let servers = this.share_servers.read().expect("Failed to get share servers lock");
            let dav_handler = servers.get(&provider_id);
            if let Some(dav_handler) = dav_handler {
                dbg!("Found the handler");
                let dav_handler = dav_handler.clone();
                // TODO use original uri instead
                let uri = format!("{}{}", self.endpoint, req.uri()).parse().unwrap();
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
                dbg!("Failed 1");
                Box::pin(async {
                    Ok(Response::builder()
                        .status(404)
                        .body(axum_core::body::Body::empty())
                        .unwrap())
                })
            }
        // } else {
        //     dbg!("Failed 2");
        //     Box::pin(async {
        //         Ok(Response::builder()
        //             .status(404)
        //             .body(axum_core::body::Body::empty())
        //             .unwrap())
        //     })
        // }
    }
}
