use axum::Router;
use ocm_server_axum::{discoverable_server::discovery, receiving_server::recieving_server};

#[tokio::main]
async fn main() {
    let app = 
    Router::new()
        .merge(discovery())
        .merge(recieving_server());

    let listener = tokio::net::TcpListener::bind("0.0.0.0:3000").await.unwrap();
    axum::serve(listener, app).await.unwrap();
}

