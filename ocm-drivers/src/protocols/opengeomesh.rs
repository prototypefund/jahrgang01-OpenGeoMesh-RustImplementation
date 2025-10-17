use ocm_types::common::ShareType;
use serde_json::json;
use std::{
    collections::HashMap,
    convert::Infallible,
    marker::PhantomData,
    pin::Pin,
    task::{Context, Poll},
};
use tower::Service;

use http::{Request, Response, Uri};
use ogcapi_proxy::{CollectionProxy, CollectionsProxy};

use crate::{
    protocols::Protocol,
    resources::{Resource, ogcapi::CollectionResource},
};

#[derive(Clone)]
pub struct OpenGeoMesh<R: Resource + Send + Sync> {
    endpoint: Uri,
    collections: CollectionsProxy,
    res: PhantomData<R>,
}

impl Protocol for OpenGeoMesh<CollectionResource> {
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

    fn resource_type(&self) -> ocm_types::discovery::Resource {
        ocm_types::discovery::Resource {
            name: Self::ResourceType::RESOURCE_TYPE.to_owned(),
            share_types: vec![ShareType::User],
            protocols: HashMap::from_iter(
                vec![("opengeomesh".to_string(), self.endpoint.to_string())],
            ),
        }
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
        // FIXME check token!!
        // FIXME implement read-only shares
        self.collections.call(req)
    }
}
