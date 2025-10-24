use http::Uri;

use super::shares::ProviderId;


pub trait Protocol: Send + Sync + 'static
{
    fn new(endpoint: Uri) -> Self where Self: Sized;

    /// Share a resource using this [Protocol]. Returns the necessary metadata to access the shared
    /// resource.
    fn share_resource(
        &self,
        provider_id: &ProviderId,
    ) -> Result<ocm_types::share::Protocol, &'static str>;
    
    fn endpoint(&self) -> &Uri;

    fn identifier(&self) -> &'static str;

}
