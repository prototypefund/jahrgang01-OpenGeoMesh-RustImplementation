use axum::{extract::State, middleware::from_fn, routing::post, Extension, Json, Router};
use http::StatusCode;
use ocm_types::{
    error::Error, notification::NewNotification, share::SendingServer
};
use opencloudmesh::{drivers::shares::ShareRepo, notifications::{receive_notification, NOTIFICATION_ENDPOINT}};

use crate::http_signatures::ocm_signature_validation_middleware;


#[derive(Debug, Clone, Default)]
pub struct AppState<S: ShareRepo> {
    sent_shares: S,
    received_shares: S,
}

pub fn notifications<S: ShareRepo + 'static>(sent_shares: S, received_shares: S) -> Router {
    let state = AppState{
        sent_shares,
        received_shares,
    };
    Router::new()
        .route(NOTIFICATION_ENDPOINT, post(handler))
        .layer(from_fn(ocm_signature_validation_middleware))
        .with_state(state)
}

pub async fn handler<S: ShareRepo>(
    State(state): State<AppState<S>>,
    Extension(sending_server): Extension<SendingServer>,
    Json(new_notification): Json<NewNotification>,
) -> Result<(StatusCode, ()), (StatusCode, Json<Error>)> {
    dbg!(&new_notification);
    receive_notification(&state.sent_shares, &state.received_shares, sending_server, new_notification)
        .await
        .map_err(|(code, err)| (code, Json(err)))
        .map(|_resp| (StatusCode::NO_CONTENT, ()))
}
