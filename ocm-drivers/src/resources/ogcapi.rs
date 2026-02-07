// SPDX-FileCopyrightText: 2026 Matthias Kraus <info@opengeomesh.org>
//
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Provide OGC API collections as sharable Resources.

use http::Uri;
use ogcapi_types::common::{Collection, Linked};
use opencloudmesh::{
    common::HttpClient,
    drivers::resources::{Resource, ResourceError, ResourceRepo},
};
use serde::Serialize;
use serde_json::Value;

/// Sharable resources ("collections") on a [OGC API](https://developer.ogc.org/) Service.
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

/// Provides all accessible collections of an OGC API as sharable Resources.
impl<C: HttpClient + std::fmt::Debug + Clone + Send + Sync> ResourceRepo for OgcApi<C> {
    type Item = CollectionResource;

    async fn get_resource(&self, resource_id: &str) -> Result<Self::Item, ResourceError> {
        // TODO this should be resolved from ogcapi root path
        let collection_uri = format!("{}collections", self.endpoint)
            .parse()
            .map_err(|e: http::uri::InvalidUri| ResourceError::InvalidResourceId(e.to_string()))?;
        match self.http_client.get(&collection_uri).await {
            Ok(response) => {
                let collections: Value = serde_json::from_str(&response).map_err(|e| {
                    ResourceError::InvalidResource(format!(
                        "Failed to parse response from {collection_uri}: {e}"
                    ))
                })?;

                let collections = collections
                    .get("collections")
                    .expect("Response didn't contain collections")
                    .as_array()
                    .expect("collections must be an array!");

                let mut collection: Collection = collections
                    .iter()
                    .find(|c| c.get("id").is_some_and(|id| id == resource_id))
                    .inspect(|c| {
                        #[cfg(feature = "tracing")]
                        tracing::trace!("Collection json: {}", c)
                    })
                    .and_then(|c| dbg!(serde_json::from_value(c.to_owned())).ok())
                    .ok_or(ResourceError::NotFound)?;
                let mut uri =
                    collection
                        .links
                        .get_base_url()
                        .ok_or(ResourceError::InvalidResource(
                            "Missing Base Url".to_string(),
                        ))?;
                if let Some((_, ref relative_uri)) = uri.path().split_once("collections/") {
                    // Try to fix path to the base path of this Resource Repo. This avoids
                    // issues with OGC API Services which are accessed by this service via a different
                    // URI then returned in the link-relations.
                    uri.set_path(&format!(
                        "{}collections/{relative_uri}",
                        self.endpoint.path()
                    ));
                    let _ = uri.set_host(self.endpoint.host());
                    let _ = uri.set_port(self.endpoint.port().map(|p| p.as_u16()));
                };
                // drop query of base path
                uri.set_query(None);

                Ok(CollectionResource {
                    uri: uri.to_string(),
                    collection,
                })
            }
            Err(e) => Err(ResourceError::InvalidResource(format!(
                "Failed to access OGCAPI: {e}"
            ))),
        }
    }

    fn resource_types(&self) -> &'static [&'static str] {
        &[Self::Item::RESOURCE_TYPE]
    }
}

/// Sharable [OGC API Collection](https://features.developer.ogc.org/) on a OGC API Server.
#[derive(Debug, Clone, Serialize, Default)]
pub struct CollectionResource {
    uri: String,
    collection: Collection,
}

impl Resource for CollectionResource {
    const RESOURCE_TYPE: &str = "ogcapi";

    fn uri(&self) -> &str {
        &self.uri
    }

    fn name(&self) -> &str {
        self.collection
            .title
            .as_ref()
            .unwrap_or(&self.collection.id)
    }
}
