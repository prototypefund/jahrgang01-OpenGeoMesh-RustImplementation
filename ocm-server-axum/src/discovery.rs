use std::collections::HashMap;

use axum::{Json, Router, extract::State, response::IntoResponse, routing::get};
use ocm_types::{
    common::ShareType,
    discovery::{Discovery, PublicKey, Resource},
};
use opencloudmesh::discovery::{DISCOVERY_ENDPOINT, LEGACY_DISCOVERY_ENDPOINT};

pub fn discovery(fqdn: &str) -> Router {
    // TODO this should be generated from config
    let state = Discovery {
        enabled: true,
        api_version: "1.2.0-wip".to_string(),
        endpoint: format!("https://{fqdn}"),
        provider: None,
        // resources as provided by nextcloud
        resource_types: vec![Resource {
            name: "file".to_string(),
            share_types: vec![ShareType::User, ShareType::Group],
            protocols: HashMap::from_iter(
                vec![("webdav".to_string(), "/res/webdav".to_string())].into_iter(),
            ),
        }],
        capabilities: None,
        criteria: None,
        public_key: Some(PublicKey {
            // FIXME must be identical to current discovery endpoint
            key_id: format!("https://{fqdn}/.well-known/ocm#signature"),
            public_key_pem: "-----BEGIN PUBLIC KEY-----\nMIIBIjANBgkqhkiG9w0BAQEFAAOCAQ8AMIIBCgKCAQEAiB3dXEbpC3HywP74Gk8W\nxf83RRszfL/KchnWRgjh/V1v2bQtPt7kqA2OjQot8frWb1KRv3J5YhuL/vTPv4n2\nnzy15adOts9veqZL+DAmkXITLMz0s8cibWfOBmHxtRozmyZ7svKhn2iDQ4+9lngi\nvd0sQ2keiJp8dXVn7Qo9GLhFbSUtfPSJAHQaqKxqslbuiwDwbSmKdqHHVuyI1E2C\nF/MzhnwY+KR8mhv/42EiAYQ+LwHYVJdh+SdN0SocbsobT52DY1Gply46D1O03c4/\nygpGbvABWxhy/tNfRB1i0uuwwcMT6iV5umE6Ayafegla7WJGNVll80n8ldUQSqXT\nYwIDAQAB\n-----END PUBLIC KEY-----\n".to_string(),
        }),
    };

    Router::new()
        .route(DISCOVERY_ENDPOINT, get(handler))
        .route(LEGACY_DISCOVERY_ENDPOINT, get(handler))
        .route(
            format!("{LEGACY_DISCOVERY_ENDPOINT}/").as_str(),
            get(handler),
        )
        .with_state(state)
}

pub async fn handler(State(discovery): State<Discovery>) -> impl IntoResponse {
    Json(discovery)
}
