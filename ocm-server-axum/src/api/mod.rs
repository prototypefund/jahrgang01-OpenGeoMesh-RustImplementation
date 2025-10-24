#[cfg(feature = "ogcapi")]
mod ogcapi;
#[cfg(feature = "ogcapi")]
pub use ogcapi::ogcapi;

use std::sync::Arc;


use axum::{
    Extension, Json, Router,
    extract::{Path, State},
    response::{IntoResponse, Response},
    routing::{delete, get},
};
use http::{HeaderValue, StatusCode, Uri};
use ocm_drivers::protocols::Protocol;
use ocm_types::{common::OcmAddress, notification::NewNotification, share::NewShare};
use opencloudmesh::{
    discovery::discover,
    drivers::{
        resources::{Resource, ResourceRepo},
        shares::{ProviderId, ReceivedShareRepo, SentShareRepo, ShareRepoError},
        users::User,
    },
    notifications::send_notification,
    share::SendShareError,
};
use serde::Deserialize;
use serde_json::json;
use tower_allowed_hosts::Host;
#[cfg(feature = "tracing")]
use tracing::instrument;
use uuid::Uuid;

use crate::http_client::ReqwestClient;

const OUTBOX_ROUTE: &str = "/sent-shares";

#[derive(Clone)]
struct AppState<S, SS, RT, R>
where
    S: ReceivedShareRepo,
    SS: SentShareRepo,
    RT: Resource,
    R: ResourceRepo<Item = RT>,
{
    sent_shares: SS,
    received_shares: S,
    resource_repo: R,
    supported_protocols: Arc<Vec<Box<dyn Protocol>>>,
    allow_http_fallback: bool,
    scheme: String,
}

pub fn user_api<S, SS, RT, R>(
    sent_shares: SS,
    received_shares: S,
    resource_repo: R,
    supported_protocols: Arc<Vec<Box<dyn Protocol>>>,
    allow_http_fallback: bool,
    scheme: &str,
) -> Router
where
    S: ReceivedShareRepo + 'static,
    SS: SentShareRepo<ResourceType = RT> + 'static,
    RT: Resource + 'static,
    R: ResourceRepo<Item = RT> + 'static,
{
    let state = AppState {
        sent_shares,
        received_shares,
        resource_repo,
        supported_protocols,
        allow_http_fallback,
        scheme: scheme.to_string(),
    };

    Router::new()
        .route("/received-shares", get(list_received_shares))
        .route(OUTBOX_ROUTE, get(list_sent_shares).post(send_share))
        .route(
            &format!("{OUTBOX_ROUTE}/{{provider_id}}"),
            delete(delete_sent_share),
        )
        .with_state(state)
}

async fn list_received_shares<S, SS, RT, R>(
    State(state): State<AppState<S, SS, RT, R>>,
    Extension(Host(ocm_server_address)): Extension<Host>,
    Extension(user): Extension<User>,
) -> impl IntoResponse
where
    S: ReceivedShareRepo,
    SS: SentShareRepo,
    RT: Resource,
    R: ResourceRepo<Item = RT>,
{
    match state
        .received_shares
        .get_by_recipient(
            &format!("{}@{}", user.id, ocm_server_address)
                .try_into()
                .expect("Invalid OCM Address"),
        )
        .await
    {
        Ok(shares) => {
            let shares: Vec<NewShare> = shares.into_iter().map(|x| x.0).collect();
            (http::StatusCode::OK, Json(json!({"shares": shares})))
        }
        Err(e) => (e.status_code(), Json(json!(e))),
    }
}

async fn list_sent_shares<S, SS, RT, R>(
    State(state): State<AppState<S, SS, RT, R>>,
    Extension(Host(ocm_server_address)): Extension<Host>,
    Extension(user): Extension<User>,
) -> impl IntoResponse
where
    S: ReceivedShareRepo,
    SS: SentShareRepo,
    RT: Resource,
    R: ResourceRepo<Item = RT>,
{
    match state
        .sent_shares
        .get_by_sender(
            &format!("{}@{}", user.id, ocm_server_address)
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

#[cfg_attr(feature = "tracing", instrument(skip(state)))]
async fn send_share<S, SS, RT, R>(
    State(state): State<AppState<S, SS, RT, R>>,
    Extension(Host(ocm_server_address)): Extension<Host>,
    Extension(user): Extension<User>,
    Json(send_share_request): Json<SendShareRequest>,
) -> Result<Response, impl IntoResponse>
where
    S: ReceivedShareRepo,
    SS: SentShareRepo<ResourceType = RT>,
    RT: Resource,
    R: ResourceRepo<Item = RT>,
{
    let resource = state
        .resource_repo
        .get_resource(&send_share_request.resource)
        .await
        .map_err(|e| (e.status_code(), Json(e.into())))?;

    let receiving_server =
        Uri::try_from(send_share_request.share_with.get_server_url()).expect("Invalid share_with!");

    let provider_id: ProviderId = Uuid::new_v4().to_string().into();

    // let share_protocol = state
    //     .protocol
    //     .share_resource(&resource, &provider_id)
    //     .map_err(|e| {
    //         (
    //             StatusCode::INTERNAL_SERVER_ERROR,
    //             Json(ocm_types::error::Error {
    //                 message: format!("Failed to create share service: {e}"),
    //                 validation_errors: vec![],
    //             }),
    //         )
    //     })?;

    // FIXME
    let protocol = state
        .supported_protocols
        .first()
        .expect("No transfer protocol supported for this resource");
    let share_protocol = protocol.share_resource(&provider_id).unwrap();

    let sender: OcmAddress = format!("{}@{}", &user.id, ocm_server_address)
        .try_into()
        .expect("Invalid OCM Address");

    let client = ReqwestClient::new(format!(
        "https://{ocm_server_address}/.well-known/ocm#signature"
    ));

    let receiving_server = discover(&client, &receiving_server, state.allow_http_fallback)
        .await
        .map_err(|e| (e.status_code(), Json(e.into())))?;

    let (new_share, share_response) = opencloudmesh::share::send_share(
        &client,
        provider_id.clone().into(),
        sender,
        &receiving_server,
        send_share_request.share_with,
        &resource,
        share_protocol,
    )
    .await
    .map_err(|e| (e.status_code(), Json(e.into())))?;

    state
        .sent_shares
        .insert(new_share, resource)
        .await
        .map_err(SendShareError::from)
        .map_err(|e| (e.status_code(), Json(e.into())))?;

    let response: (StatusCode, [(http::HeaderName, HeaderValue); 1], String) = (
        StatusCode::CREATED,
        [(
            http::header::LOCATION,
            // FIXME shouldn't be necessary to hardcode "/sharing"
            HeaderValue::try_from(format!(
                "{}://{ocm_server_address}/sharing{OUTBOX_ROUTE}/{}",
                state.scheme,
                String::from(provider_id)
            ))
            .unwrap(),
        )],
        format!("{share_response:#?}"),
    );
    Ok::<Response, (http::StatusCode, Json<ocm_types::error::Error>)>(response.into_response())
}

async fn delete_sent_share<S, SS, RT, R>(
    State(state): State<AppState<S, SS, RT, R>>,
    Extension(Host(ocm_server_address)): Extension<Host>,
    Extension(user): Extension<User>,
    Path(provider_id): Path<String>,
) -> Result<impl IntoResponse, impl IntoResponse>
where
    S: ReceivedShareRepo,
    SS: SentShareRepo<ResourceType = RT>,
    RT: Resource,
    R: ResourceRepo<Item = RT>,
{
    let client = ReqwestClient::new(format!(
        "https://{ocm_server_address}/.well-known/ocm#signature"
    ));

    let (share, _) = state
        .sent_shares
        .get(&provider_id)
        .await
        .map_err(|e| (e.status_code(), Json(e)))?;

    if user.id == share.sender.get_identifier() {
        let receiving_server_address =
            Uri::try_from(share.share_with.get_server_url()).expect("Invalid share_with!");
        if let Ok(discovery) = discover(
            &client,
            &receiving_server_address,
            state.allow_http_fallback,
        )
        .await
        {
            let notification = NewNotification {
                notification_type: "SHARE_UNSHARED".to_string(),
                resource_type: share.resource_type,
                provider_id: share.provider_id,
                // TODO include values necessary for Nextcloud compatibility
                notification: None,
            };
            // the notification is optional, therefore failures can be ignored
            let _ = send_notification(&client, &discovery, notification).await;
        }
        state
            .sent_shares
            .remove(&provider_id)
            .await
            .map_err(|e| (e.status_code(), Json(e)))?;
        // TODO send SHARE_UNSHARE notification
        Ok(())
    } else {
        Err((http::StatusCode::NOT_FOUND, Json(ShareRepoError::NotFound)))
    }
}
