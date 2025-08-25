use std::sync::Arc;

use axum::{Extension, Json, Router, extract::State, response::IntoResponse, routing::get};
use htpasswd_verify::Htpasswd;
use http::Uri;
use ocm_drivers::resources::{Resource, ResourceRepo};
use ocm_types::{
    common::OcmAddress,
    share::{NewShare, WebDavPermissions},
};
use opencloudmesh::{
    discovery::discover,
    drivers::{shares::ShareRepo, users::User},
};
use serde::Deserialize;
use serde_json::json;

use crate::{auth, http_client::ReqwestClient};

#[derive(Debug, Clone)]
struct AppState<S, R>
where
    S: ShareRepo,
    R: ResourceRepo,
{
    sent_shares: S,
    received_shares: S,
    resource_repo: R,
    allow_http_fallback: bool
}

pub fn user_api<S: ShareRepo + 'static, R: ResourceRepo + 'static>(
    htpasswd_data: &str,
    sent_shares: S,
    received_shares: S,
    resource_repo: R,
    allow_http_fallback: bool
) -> Router {
    let state = AppState {
        sent_shares,
        received_shares,
        resource_repo,
        allow_http_fallback
    };

    let htpasswd_verify = Arc::new(Htpasswd::new_owned(htpasswd_data));

    Router::new()
        .route("/received-shares", get(list_received_shares))
        .route("/sent-shares", get(list_sent_shares).post(send_share))
        .with_state(state)
        .layer(axum::middleware::from_fn_with_state(
            htpasswd_verify,
            auth::htpasswd_basic_auth,
        ))
}

async fn list_received_shares<S: ShareRepo, R: ResourceRepo>(
    State(state): State<AppState<S, R>>,
    Extension(user): Extension<User>,
) -> impl IntoResponse {
    match state
        .received_shares
        .get_by_recipient(
            &format!("{}@localhost:3000", user.id)
                .try_into()
                .expect("Invalid OCM Address"),
        )
        .await
    {
        Ok(shares) => (http::StatusCode::OK, Json(json!({"shares": shares}))),
        Err(e) => (e.status_code(), Json(json!(e))),
    }
}

async fn list_sent_shares<S: ShareRepo, R: ResourceRepo>(
    State(state): State<AppState<S, R>>,
    Extension(user): Extension<User>,
) -> impl IntoResponse {
    match state
        .sent_shares
        .get_by_sender(
            &format!("{}@localhost:3000", user.id)
                .try_into()
                .expect("Invalid OCM Address"),
        )
        .await
    {
        Ok(shares) => (http::StatusCode::OK, Json(json!({"shares": shares}))),
        Err(e) => (e.status_code(), Json(json!(e))),
    }
}

#[derive(Debug, Clone, Deserialize)]
struct SendShareRequest {
    /// recipient of the new share
    share_with: OcmAddress,
    /// URI of the resource that shall be shared
    resource: String,
}

async fn send_share<S: ShareRepo, R: ResourceRepo>(
    State(state): State<AppState<S, R>>,
    Extension(user): Extension<User>,
    Json(send_share_request): Json<SendShareRequest>,
) -> Result<String, String> {
    // FIXME proper return types (201, Location, Body Share)
    let resource = state
        .resource_repo
        .get_resource(&send_share_request.resource)
        .expect("Invalid resource!");

    let receiving_server =
        Uri::try_from(send_share_request.share_with.get_server_url()).expect("Invalid share_with!");

    let new_share = NewShare {
        share_with: send_share_request.share_with,
        name: resource.name().to_string(),
        description: None,
        provider_id: "test".to_string(),
        // FIXME owner should be provided by resource
        owner: format!("{}@localhost:3000", &user.id),
        sender: format!("{}@localhost:3000", &user.id).try_into().expect("Invalid OCM Address"),
        owner_display_name: Some(user.name.clone()),
        sender_display_name: Some(user.name.clone()),
        share_type: ocm_types::common::ShareType::User,
        resource_type: resource.resource_type().to_string(),
        expiration: None,
        code: Some("asdf".to_string()),
        protocol: ocm_types::share::Protocol {
            name: "multi".to_string(),
            webdav: Some(dummy_resource_to_webdav(resource)),
            ..Default::default()
        },
    };

    let receiving_server = discover(&ReqwestClient, &receiving_server, state.allow_http_fallback)
        .await
        .map_err(|e| format!("{e:?}"))?;
    let share_response = opencloudmesh::share::send_share(
        &ReqwestClient,
        &state.sent_shares,
        &receiving_server,
        new_share,
    )
    .await;
    println!("{share_response:#?}");
    Ok(format!("{share_response:#?}"))
}

fn dummy_resource_to_webdav(resource: impl Resource) -> ocm_types::share::WebDavProperties {
    ocm_types::share::WebDavProperties {
        uri: format!("https://fqdn/some-webdav/{}", resource.uri()),
        shared_secret: Some("password".to_string()),
        permissions: vec![WebDavPermissions::Read],
        requirements: vec![],
    }
}
