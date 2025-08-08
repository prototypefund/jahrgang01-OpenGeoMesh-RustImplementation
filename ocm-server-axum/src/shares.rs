use axum::{
    Extension, Json, Router, extract::State, middleware::from_fn, response::IntoResponse,
    routing::post,
};
use http::StatusCode;
use ocm_types::{discovery::Criterium, share::{NewShare, SendingServer, ShareCreationResponse}};
use opencloudmesh::{drivers::{shares::ShareRepo, users::UserRepo}, share::{receive_share, SHARE_ENDPOINT}};
use tower_allowed_hosts::Host;

use crate::http_signatures::ocm_signature_validation_middleware;

#[derive(Debug, Clone)]
pub struct AppState<S: ShareRepo, U: UserRepo> {
    shares: S,
    users: U,
    require_signature: bool
}

pub fn receiving_server<S: ShareRepo + 'static, U: UserRepo + 'static>(
    shares: S,
    users: U,
    require_signature: bool,
) -> Router {
    let state = AppState { shares, users, require_signature };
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
    authenticated_sending_server: Option<Extension<SendingServer>>,
    Json(new_share): Json<NewShare>,
) -> Result<(StatusCode, Json<ShareCreationResponse>), impl IntoResponse> {
    println!("{:?}", &new_share);
    let res = receive_share(
        &state.shares,
        &state.users,
        &fqdn,
        new_share,
        if state.require_signature { vec![Criterium::HttpRequestSignatures]} else {vec![]},
        authenticated_sending_server.map(|s| s.0),
    )
    .await
    .map_err(|e| (e.status_code(), Json(e)))
    .map(|resp| (StatusCode::CREATED, Json(resp)));
    println!("{:?}", &res);
    println!("{:?}", &state.shares);
    res
}
