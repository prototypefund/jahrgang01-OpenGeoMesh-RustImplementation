use axum::{Json, extract::State, response::IntoResponse};
use ocm_types::discovery::Discovery;

pub async fn discovery(State(discovery): State<Discovery>) -> impl IntoResponse {
    Json(discovery)
}
