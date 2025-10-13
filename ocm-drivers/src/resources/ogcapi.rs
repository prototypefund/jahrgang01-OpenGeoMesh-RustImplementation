use http::Uri;
use ogcapi_types::common::{Collection, Collections, Linked};
use opencloudmesh::common::HttpClient;

use crate::resources::{Resource, ResourceRepo};

#[derive(Debug, Clone)]
pub struct OgcApi<C: HttpClient> {
    http_client: C,
    endpoint: Uri,
}

impl<C: HttpClient> OgcApi<C> {
    pub fn new(http_client: C, endpoint: Uri) -> Self {
        Self {
            http_client,
            endpoint,
        }
    }
}

impl<C: HttpClient + Clone + Send + Sync> ResourceRepo for OgcApi<C> {
    type Item = CollectionResource;

    async fn get_resource(&self, resource_id: &str) -> Result<Self::Item, super::ResourceError> {
        // TODO this should be resolved from ogcapi root path
        let collection_uri = format!("{}/collections", self.endpoint).parse().map_err(
            |e: http::uri::InvalidUri| super::ResourceError::InvalidResourceId(e.to_string()),
        )?;
        match self.http_client.get(&collection_uri).await {
            Ok(response) => {
                dbg!(&response);
                let collections: Collections = serde_json::from_str(&response)
                    .map_err(|e| super::ResourceError::InvalidResource(e.to_string()))?;
                let mut collection: Collection = collections
                    .collections
                    .into_iter()
                    .find(|c| c.id == resource_id)
                    .ok_or(super::ResourceError::NotFound)?;
                let mut uri = collection
                    .links
                    .get_base_url()
                    .ok_or(super::ResourceError::InvalidResource(
                        "Missing Base Url".to_string(),
                    ))?;
                    // drop query of base path
                uri.set_query(None);

                Ok(CollectionResource { uri: uri.to_string(), collection })
            }
            Err(e) => Err(super::ResourceError::InvalidResource(format!(
                "Failed to access OGCAPI: {e}"
            ))),
        }
    }
}

#[derive(Debug, Clone)]
pub struct CollectionResource {
    uri: String,
    collection: Collection,
}

impl Resource for CollectionResource {
    fn uri(&self) -> &str {
        &self.uri
    }

    fn name(&self) -> &str {
        self.collection
            .title
            .as_ref()
            .unwrap_or(&self.collection.id)
    }

    fn resource_type(&self) -> &str {
        // FIXME decide for name
        "map"
    }
}
