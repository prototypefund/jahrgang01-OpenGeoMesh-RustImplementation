use axum::{extract::State, response::IntoResponse, routing::get, Json, Router};
use ocm_types::discovery::Discovery;
use opencloudmesh::discovery::{DISCOVERY_ENDPOINT, LEGACY_DISCOVERY_ENDPOINT};

pub fn discovery(fqdn: &str) -> Router {
    // TODO this should be generated from config
    let state = Discovery {
        enabled: true,
        api_version: "1.2.0-wip".to_string(),
        endpoint: format!("https://{fqdn}"),
        provider: None,
        resource_types: vec![],
        capabilities: None,
        criteria: None,
        public_key: None,
    };

    Router::new()
        .route(DISCOVERY_ENDPOINT, get(handler))
        .route(LEGACY_DISCOVERY_ENDPOINT, get(handler))
        .with_state(state)
}

pub async fn handler(State(discovery): State<Discovery>) -> impl IntoResponse {
    Json(discovery)
}
