//! Protocols are used to exchange data between OCM Servers.
//! They are bound to a [ResourceType](crate::resources::Resource) which can be exchanged using
//! this protocol.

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

    /// Share a resource using this [Protocol]. Returns the necessary metadata to access the shared
    /// resource.
    fn share_resource(
        &mut self,
        resource: &Self::ResourceType,
        provider_id: &ProviderId,
    ) -> impl Future<Output = Result<ocm_types::share::Protocol, &'static str>> + Send + Sync;

    /// Get metadata to advertise this protocol to other OCM Servers via Discovery.
    fn resource_type(&self) -> ocm_types::discovery::Resource;
}

