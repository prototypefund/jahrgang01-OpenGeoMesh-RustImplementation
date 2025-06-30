use axum::{extract::State, response::IntoResponse, routing::get, Json, Router};
use ocm_types::discovery::Discovery;

pub fn discovery() -> Router {
    // TODO this should be generated from config
    let state = Discovery {
        enabled: true,
        api_version: "1.2.0-wip".to_string(),
        endpoint: "http://localhost:3000".to_string(),
        provider: None,
        resource_types: vec![],
        capabilities: None,
        criteria: None,
        public_key: None,
    };

    Router::new()
        .route("/.well-known/ocm", get(handler))
        .route("/ocm-provider", get(handler))
        .with_state(state)
}

pub async fn handler(State(discovery): State<Discovery>) -> impl IntoResponse {
    Json(discovery)
}
