use axum::{extract::State, middleware::from_fn, response::IntoResponse, routing::post, Extension, Json, Router};
use http::StatusCode;
use ocm_drivers::{shares::ShareRepo, users::UserRepo};
use ocm_types::share::{NewShare, ShareCreationResponse};
use opencloudmesh::share::{SHARE_ENDPOINT, receive_share};
use tower_allowed_hosts::Host;

use crate::http_signatures::ocm_signature_validation_middleware;

#[derive(Debug, Clone)]
pub struct AppState<S: ShareRepo, U: UserRepo> {
    shares: S,
    users: U,
}

pub fn receiving_server<S: ShareRepo + 'static, U: UserRepo + 'static>(
    shares: S,
    users: U,
    require_signature: bool,
) -> Router {
    let state = AppState { shares, users };
    let router = Router::new().route(SHARE_ENDPOINT, post(handler));
    if require_signature {
        router.layer(from_fn(ocm_signature_validation_middleware))
    } else {
        router
    }
    .with_state(state)
}

pub async fn handler<S: ShareRepo, U: UserRepo>(
    State(state): State<AppState<S, U>>,
    Extension(Host(fqdn)): Extension<Host>,
    Json(new_share): Json<NewShare>,
) -> Result<(StatusCode, Json<ShareCreationResponse>), impl IntoResponse> {
    println!("{:?}", &new_share);
    let res = receive_share(&state.shares, &state.users, &fqdn, new_share)
        .await
        .map_err(|e| (e.status_code(), Json(e)))
        .map(|resp| (StatusCode::CREATED, Json(resp)));
    println!("{:?}", &res);
    res
}
