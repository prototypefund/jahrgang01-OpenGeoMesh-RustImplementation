use http::Uri;
use opencloudmesh::drivers::shares::ProviderId;

use crate::resources::Resource;

pub mod webdav;

pub trait Protocol<R: Resource>: Clone + Send + Sync {
    fn new(endpoint: Uri) -> Self;
    fn share_resource(
        &mut self,
        resource: &R,
        provider_id: &ProviderId,
    ) -> Result<ocm_types::share::Protocol, &'static str>;
}

