use axum::{Json, Router, extract::State, routing::post};
use http::StatusCode;
use ocm_drivers::{shares::ShareRepo, users::UserRepo};
use ocm_types::{
    error::Error,
    share::{NewShare, ShareCreationResponse},
};
use opencloudmesh::share::{receive_share, SHARE_ENDPOINT};


#[derive(Debug, Clone)]
pub struct AppState<S: ShareRepo, U: UserRepo> {
    shares: S,
    users: U,
    fqdn: &'static str,
}

pub fn receiving_server<S: ShareRepo + 'static, U: UserRepo + 'static>(shares: S, users: U, fqdn: &'static str) -> Router {
    let state = AppState{
        shares,
        users,
        fqdn
    };
    Router::new()
        .route(SHARE_ENDPOINT, post(handler))
        .with_state(state)
}

pub async fn handler<S: ShareRepo, U: UserRepo>(
    State(state): State<AppState<S, U>>,
    Json(new_share): Json<NewShare>,
) -> Result<(StatusCode, Json<ShareCreationResponse>), (StatusCode, Json<Error>)> {
    let res = receive_share(&state.shares, &state.users, state.fqdn, new_share)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(e)))
        .map(|resp| (StatusCode::CREATED, Json(resp)));
    println!("{:?}", &res);
    res
}
