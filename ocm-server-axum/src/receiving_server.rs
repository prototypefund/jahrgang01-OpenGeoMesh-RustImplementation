use axum::{Json, Router, extract::State, routing::post};
use http::StatusCode;
use ocm_drivers::{shares::InMemoryShareRepo, users::InMemoryUserRepo};
use ocm_types::{
    error::Error,
    share::{NewShare, ShareCreationResponse},
};
use opencloudmesh::share::receive_share;


#[derive(Debug, Clone, Default)]
pub struct AppState {
    shares: InMemoryShareRepo,
    users: InMemoryUserRepo,
    fqdn: String,
}

pub fn recieving_server() -> Router {
    let state = AppState::default();
    Router::new()
        .route("/shares", post(handler))
        .with_state(state)
}

pub async fn handler(
    State(state): State<AppState>,
    Json(new_share): Json<NewShare>,
) -> Result<(StatusCode, Json<ShareCreationResponse>), (StatusCode, Json<Error>)> {
    receive_share(&state.shares, &state.users, &state.fqdn, new_share)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(e)))
        .map(|resp| (StatusCode::CREATED, Json(resp)))
}
