//! Protocols are used to exchange data between OCM Servers.
//! They are bound to a [ResourceType](crate::resources::Resource) which can be exchanged using
//! this protocol.

use axum_core::extract::Request;
use http::Uri;
use opencloudmesh::drivers::{resources::Resource, shares::{ProviderId, SentShareRepo}};
use tower::Service;

pub mod opengeomesh;
pub mod webdav;

pub trait Protocol<S>: Clone + Send + Sync + Service<Request<axum_core::body::Body>>
where
    S: SentShareRepo,
{
    type ResourceType: Resource;

    const IDENTIFIER: &'static str;

    fn new(endpoint: Uri, sent_shares: S) -> Self;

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
