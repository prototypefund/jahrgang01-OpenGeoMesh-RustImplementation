use std::collections::HashMap;

use axum::{Extension, Json, Router, extract::State, response::IntoResponse, routing::get};
use ocm_types::{
    common::ShareType,
    discovery::{Criterium, Discovery, PublicKey, Resource},
};
use opencloudmesh::discovery::{DISCOVERY_ENDPOINT, LEGACY_DISCOVERY_ENDPOINT};
use tower_allowed_hosts::Host;

use crate::http_signatures::key_provider;

#[derive(Debug, Clone)]
pub struct AppState {
    scheme: &'static str,
    require_signature: bool,
    public_key: Option<String>,
}

pub async fn discovery(scheme: &'static str, require_signature: bool) -> Router {
    let public_key = if require_signature {
        Some(
            key_provider::get_or_create_secret_key()
                .await
                .map_err(|e| e.to_string())
                .expect("Failed to get key for signatures")
                .public_key()
                .to_pem(),
        )
    } else {
        None
    };
    Router::new()
        .route(DISCOVERY_ENDPOINT, get(handler))
        .route(LEGACY_DISCOVERY_ENDPOINT, get(handler))
        .route(
            format!("{LEGACY_DISCOVERY_ENDPOINT}/").as_str(),
            get(handler),
        )
        .with_state(AppState {
            scheme,
            require_signature,
            public_key,
        })
}

pub async fn handler(
    Extension(Host(fqdn)): Extension<Host>,
    State(state): State<AppState>,
) -> impl IntoResponse {
    let (scheme, require_signature) = (state.scheme, state.require_signature);
    // TODO this should be generated from config
    let discovery = Discovery {
        enabled: true,
        api_version: "1.2.0-wip".to_string(),
        endpoint: format!("{scheme}://{fqdn}"),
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
        criteria: if require_signature {
            Some(vec![Criterium::HttpRequestSignatures])
        } else {
            None
        },
        public_key: if state.public_key.is_some() {
            Some(PublicKey {
                // FIXME must be identical to current discovery endpoint
                key_id: format!("{scheme}://{fqdn}/.well-known/ocm#signature"),
                public_key_pem: state.public_key.unwrap().clone(),
            })
        } else {
            None
        },
    };
    Json(discovery)
}
