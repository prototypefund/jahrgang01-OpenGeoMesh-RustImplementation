use axum::{Json, Router, extract::State, routing::post};
use http::StatusCode;
use ocm_drivers::{shares::ShareRepo, users::UserRepo};
use ocm_types::{
    error::Error, notification::NewNotification
};
use opencloudmesh::notifications::{receive_notification, NOTIFICATION_ENDPOINT};


#[derive(Debug, Clone, Default)]
pub struct AppState<S: ShareRepo> {
    sent_shares: S,
    received_shares: S,
}

pub fn notifications<S: ShareRepo + 'static, U: UserRepo + 'static>(sent_shares: S, received_shares: S) -> Router {
    let state = AppState{
        sent_shares,
        received_shares,
    };
    Router::new()
        .route(NOTIFICATION_ENDPOINT, post(handler))
        .with_state(state)
}

pub async fn handler<S: ShareRepo>(
    State(state): State<AppState<S>>,
    Json(new_notification): Json<NewNotification>,
) -> Result<(StatusCode, ()), (StatusCode, Json<Error>)> {
    receive_notification(&state.sent_shares, &state.received_shares, new_notification)
        .await
        .map_err(|(code, err)| (code, Json(err)))
        .map(|_resp| (StatusCode::NO_CONTENT, ()))
}
