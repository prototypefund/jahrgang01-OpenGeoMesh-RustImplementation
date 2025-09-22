use serde_json::json;
use tower::Service;
use std::{collections::HashMap, convert::Infallible, marker::PhantomData, pin::Pin, task::{Context, Poll}};

use http::{Request, Response, Uri};
use ogcapi_proxy::{CollectionProxy, CollectionsProxy};

use crate::{protocols::Protocol, resources::{ogcapi::CollectionResource, Resource}};

#[derive(Clone)]
pub struct OpenGeoMesh<R: Resource + Send + Sync> {
    endpoint: Uri,
    collections: CollectionsProxy,
    res: PhantomData<R>,
}

impl Protocol
    for OpenGeoMesh<CollectionResource>
{
    type ResourceType = CollectionResource;

    fn new(endpoint: Uri) -> Self {
        Self {
            endpoint,
            collections: CollectionsProxy::empty(),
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

        // FIXME define struct (which will also be used for deserialization of received shares of
        // this protocol)
        let properties = json!({
            "uri": String::from(provider_id.to_owned()),
            "code": "dummy"
        });

        Ok(ocm_types::share::Protocol {
            name: "multi".to_string(),
            additional_protocols: HashMap::from_iter(
                vec![("opengeomesh".to_string(), properties)].into_iter(),
            ),
            ..Default::default()
        })
    }
}


impl Service<Request<axum_core::body::Body>> for OpenGeoMesh<CollectionResource> {
    type Response = Response<axum_core::body::Body>;

    type Error = Infallible;

    type Future = Pin<Box<dyn Future<Output = Result<Self::Response, Self::Error>> + Send>>;

    fn poll_ready(&mut self, _cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        Poll::Ready(Ok(()))
    }

    fn call(&mut self, req: Request<axum_core::body::Body>) -> Self::Future {
        // let path = req.uri().path().trim_start_matches('/');
        // let (provider_id, _) = path.split_once('/').unwrap_or((path, "/"));

        // #[cfg(feature = "nextcloud-hacks")]
        // let provider_id = extract_provider_id_from_basic_auth_secret(&req, provider_id);

        self.collections.call(req)

        // let this = self.clone();
        // let provider_id = provider_id.to_owned().into();
        // let servers = this
        //     .share_servers
        //     .read()
        //     .expect("Failed to get share servers lock");
        // let dav_handler = servers.get(&provider_id);
        // if let Some(dav_handler) = dav_handler {
        //     dbg!("Found the handler");
        //     let dav_handler = dav_handler.clone();
        //     // TODO use original uri instead
        //     let uri = format!(
        //         "{}/{}{}",
        //         self.endpoint,
        //         provider_id.as_ref(),
        //         req.uri().path().trim_start_matches(provider_id.as_ref())
        //     )
        //     .parse()
        //     .unwrap();
        //     let (mut parts, body) = req.into_parts();
        //     parts.uri = uri;
        //     let req = Request::from_parts(parts, body);
        //     dbg!(&req);

        //     Box::pin(async move {
        //         Ok(resp)
        //     })
        // } else {
        //     Box::pin(async {
        //         Ok(Response::builder()
        //             .status(404)
        //             .body(axum_core::body::Body::empty())
        //             .unwrap())
        //     })
        // }
    }
}
