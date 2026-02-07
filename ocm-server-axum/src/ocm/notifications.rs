// SPDX-FileCopyrightText: 2026 Matthias Kraus <info@opengeomesh.org>
//
// SPDX-License-Identifier: LGPL-3.0-or-later

use axum::{Extension, Json, Router, extract::State, middleware::from_fn, routing::post};
use http::StatusCode;
use ocm_types::{error::Error, notification::NewNotification, share::SendingServer};
use opencloudmesh::{
    drivers::shares::{SentShareRepo, ReceivedShareRepo},
    notifications::{receive_notification, NOTIFICATION_ENDPOINT},
};

use crate::http_signatures::ocm_signature_validation_middleware;
#[cfg(feature = "tracing")]
use tracing::instrument;

#[derive(Debug, Clone, Default)]
pub struct AppState<S: ReceivedShareRepo, SS: SentShareRepo> {
    sent_shares: SS,
    received_shares: S,
}

pub fn notifications<S: ReceivedShareRepo + 'static, SS: SentShareRepo + 'static>(
    sent_shares: SS,
    received_shares: S,
    require_http_signatures: bool,
) -> Router {
    let state = AppState {
        sent_shares,
        received_shares,
    };
    let router = Router::new().route(NOTIFICATION_ENDPOINT, post(handler));

    let router = if require_http_signatures {
        router.layer(from_fn(ocm_signature_validation_middleware))
    } else {
        // FIXME
        router.layer(Extension(SendingServer::from("http://localhost:8080")))
    };

    router.with_state(state)
}

#[cfg_attr(feature = "tracing", instrument)]
pub async fn handler<S: ReceivedShareRepo, SS: SentShareRepo>(
    State(state): State<AppState<S, SS>>,
    Extension(sending_server): Extension<SendingServer>,
    Json(new_notification): Json<NewNotification>,
) -> Result<(StatusCode, ()), (StatusCode, Json<Error>)> {
    receive_notification(
        &state.sent_shares,
        &state.received_shares,
        sending_server,
        new_notification,
    )
    .await
    .map_err(|(code, err)| (code, Json(err)))
    .map(|_resp| (StatusCode::NO_CONTENT, ()))
}
