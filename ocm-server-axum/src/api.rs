use std::sync::Arc;

use axum::{Extension, Json, Router, extract::State, response::IntoResponse, routing::get};
use htpasswd_verify::Htpasswd;
use opencloudmesh::drivers::{shares::ShareRepo, users::User};
use serde_json::json;

use crate::auth;

#[derive(Debug, Clone)]
pub struct AppState<S: ShareRepo, R: ShareRepo> {
    sent_shares: S,
    received_shares: R,
}

pub fn user_api<S: ShareRepo + 'static, R: ShareRepo + 'static>(
    htpasswd_data: &str,
    sent_shares: S,
    received_shares: R,
) -> Router {
    let state = AppState {
        sent_shares,
        received_shares,
    };

    let htpasswd_verify = Arc::new(Htpasswd::new_owned(htpasswd_data));

    Router::new()
        .route("received-shares", get(list_received_shares))
        .route("sent-shares", get(list_sent_shares))
        .with_state(state)
        .layer(axum::middleware::from_fn_with_state(
            htpasswd_verify,
            auth::htpasswd_basic_auth,
        ))
}

async fn list_received_shares<S: ShareRepo, R: ShareRepo>(
    State(state): State<AppState<S, R>>,
    Extension(user): Extension<User>,
) -> impl IntoResponse {
    match state
        .received_shares
        .get_by_recipient(&format!("{}@localhost:3000", user.id))
        .await
    {
        Ok(shares) => (http::StatusCode::OK, Json(json!({"shares": shares}))),
        Err(e) => (e.status_code(), Json(json!(e))),
    }
}

async fn list_sent_shares<S: ShareRepo, R: ShareRepo>(
    State(state): State<AppState<S, R>>,
    Extension(user): Extension<User>,
) -> impl IntoResponse {
    match state
        .sent_shares
        .get_by_sender(&format!("{}@localhost:3000", user.id))
        .await
    {
        Ok(shares) => (http::StatusCode::OK, Json(json!({"shares": shares}))),
        Err(e) => (e.status_code(), Json(json!(e))),
    }
}
