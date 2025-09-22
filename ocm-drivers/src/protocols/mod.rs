use axum_core::extract::Request;
use http::Uri;
use opencloudmesh::drivers::shares::ProviderId;
use tower::Service;

use crate::resources::Resource;

pub mod webdav;
pub mod opengeomesh;

pub trait Protocol: Clone + Send + Sync + Service<Request<axum_core::body::Body>> {

    type ResourceType: Resource;

    fn new(endpoint: Uri) -> Self;
    fn share_resource(
        &mut self,
        resource: &Self::ResourceType,
        provider_id: &ProviderId,
    ) -> impl Future<Output = Result<ocm_types::share::Protocol, &'static str>> + Send + Sync;
}

