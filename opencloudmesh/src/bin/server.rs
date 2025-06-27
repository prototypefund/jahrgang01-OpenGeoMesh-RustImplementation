
use axum::{Router, routing::get};
use ocm_types::discovery::Discovery;
use opencloudmesh::discoverable_server::discovery;

#[tokio::main]
async fn main() {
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

    let app = Router::new()
        .route("/.well-known/ocm", get(discovery))
        .route("/ocm-provider", get(discovery))
        .with_state(state);

    let listener = tokio::net::TcpListener::bind("0.0.0.0:3000").await.unwrap();
    axum::serve(listener, app).await.unwrap();
}
