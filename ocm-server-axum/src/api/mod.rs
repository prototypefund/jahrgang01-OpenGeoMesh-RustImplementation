// SPDX-FileCopyrightText: 2026 Matthias Kraus <info@opengeomesh.org>
//
// SPDX-License-Identifier: LGPL-3.0-or-later

#[cfg(feature = "ogcapi")]
mod ogcapi;
use ocm_drivers::shares::monitor::ReceivedShareEvent;
#[cfg(feature = "ogcapi")]
pub use ogcapi::ogcapi;
use ogcapi_types::common::{Link, media_type::JSON};
use tokio_stream::wrappers::BroadcastStream;
use tokio_stream::{Stream, StreamExt};

use std::{collections::HashSet, sync::Arc};

use axum::{
    Extension, Json, Router,
    extract::{Path, State},
    response::{
        IntoResponse, Response, Sse,
        sse::{Event, KeepAlive},
    },
    routing::{delete, get},
};
use http::{HeaderValue, StatusCode, Uri};
use ocm_drivers::{
    protocols::Protocol, resources::ogcapi::CollectionResource,
    shares::monitor::ReceivedShareRepoMonitor,
};
use ocm_types::{
    common::{OcmAddress, ShareType},
    notification::NewNotification,
    share::NewShare,
};
use opencloudmesh::{
    discovery::discover,
    drivers::{
        protocols::Permission,
        resources::{Resource, ResourceRepo},
        shares::{ProviderId, ReceivedShareRepo, SentShareRepo, ShareRepoError},
        users::User,
    },
    notifications::send_notification,
    share::SendShareError,
};
use serde::{Deserialize, Serialize};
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
    received_shares: ReceivedShareRepoMonitor<S>,
    resource_repo: R,
    supported_protocols: Arc<Vec<Box<dyn Protocol>>>,
    scheme: String,
    client: ReqwestClient,
}

pub fn user_api<S, SS, RT, R>(
    sent_shares: SS,
    received_shares: ReceivedShareRepoMonitor<S>,
    resource_repo: R,
    supported_protocols: Arc<Vec<Box<dyn Protocol>>>,
    scheme: &str,
    client: ReqwestClient,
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
        scheme: scheme.to_string(),
        client,
    };

    Router::new()
        .route("/received-shares", get(list_received_shares))
        .route("/received-shares/subscribe", get(subscribe_received_shares))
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
        .map(|shares| {
            shares
                .into_iter()
                .map(|(new_share, _)| Share::from((new_share, vec![])))
                .collect::<Vec<Share>>()
        }) {
        Ok(shares) => (http::StatusCode::OK, Json(json!({"shares": shares}))),
        Err(e) => (e.status_code(), Json(json!(e))),
    }
}

async fn subscribe_received_shares<S, SS, RT, R>(
    State(state): State<AppState<S, SS, RT, R>>,
    Extension(Host(ocm_server_address)): Extension<Host>,
    Extension(user): Extension<User>,
) -> Sse<impl Stream<Item = Result<Event, axum::Error>>>
where
    S: ReceivedShareRepo,
    SS: SentShareRepo,
    RT: Resource,
    R: ResourceRepo<Item = RT>,
{
    let recipient: OcmAddress = format!("{}@{}", user.id, ocm_server_address)
        .try_into()
        .expect("Invalid OCM Address");

    let stream = BroadcastStream::new(state.received_shares.subscribe())
        .filter_map(|event| event.ok())
        .filter(move |share_event| share_event.get_recipient() == &recipient)
        .map(|share_event| {
            Event::default()
                .event(match share_event {
                    ReceivedShareEvent::Create(_) => "create",
                    ReceivedShareEvent::Update(_) => "update",
                    ReceivedShareEvent::Delete(_) => "delete",
                })
                .json_data(Share::from((share_event.into_share(), vec![])))
        });

    Sse::new(stream).keep_alive(KeepAlive::new())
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
        .map(|shares| {
            shares
                .into_iter()
                .map(|(new_share, resource)| {
                    let links = if resource.resource_type() == CollectionResource::RESOURCE_TYPE {
                        vec![Link {
                            // FIXME this is a potential integration risk
                            href: resource.uri().to_string(),
                            rel: "via".to_string(),
                            r#type: Some(JSON.to_string()),
                            hreflang: None,
                            title: Some("Access to the local shared resource".to_string()),
                            length: None,
                        }]
                    } else {
                        vec![]
                    };

                    Share::from((new_share, links))
                })
                .collect::<Vec<Share>>()
        }) {
        Ok(shares) => (http::StatusCode::OK, Json(json!({"shares": shares}))),
        Err(e) => (e.status_code(), Json(json!(e))),
    }
}

/// Reduced version of [NewShare] omitting secrets and protocol details.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Share {
    pub share_with: OcmAddress,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub description: Option<String>,
    pub provider_id: String,
    pub owner: OcmAddress,
    pub sender: OcmAddress,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub owner_display_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub sender_display_name: Option<String>,
    pub share_type: ShareType,
    pub resource_type: String,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub expiration: Option<i64>,
    pub protocol_names: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub links: Vec<Link>,
}

impl From<(NewShare, Vec<Link>)> for Share {
    fn from((value, links): (NewShare, Vec<Link>)) -> Self {
        let NewShare {
            share_with,
            name,
            description,
            provider_id,
            owner,
            sender,
            owner_display_name,
            sender_display_name,
            share_type,
            resource_type,
            expiration,
            protocol,
        } = value;

        let mut protocol_names: Vec<String> = protocol.additional_protocols.into_keys().collect();
        if protocol.webdav.is_some() {
            protocol_names.push("webdav".to_string());
        }
        if protocol.ssh.is_some() {
            protocol_names.push("ssh".to_string());
        }
        if protocol.webapp.is_some() {
            protocol_names.push("webapp".to_string());
        }

        Self {
            share_with,
            name,
            description,
            provider_id,
            owner,
            sender,
            owner_display_name,
            sender_display_name,
            share_type,
            resource_type,
            expiration,
            protocol_names,
            links,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
struct SendingGesture {
    /// recipient of the new share
    share_with: OcmAddress,
    /// URI of the resource that shall be shared
    resource: String,
    /// permissions granted to the recipient
    permissions: HashSet<Permission>,
}

#[cfg_attr(feature = "tracing", instrument(skip(state)))]
async fn send_share<S, SS, RT, R>(
    State(state): State<AppState<S, SS, RT, R>>,
    Extension(Host(ocm_server_address)): Extension<Host>,
    Extension(user): Extension<User>,
    Json(sending_gesture): Json<SendingGesture>,
) -> Result<Response, impl IntoResponse>
where
    S: ReceivedShareRepo,
    SS: SentShareRepo<ResourceType = RT>,
    RT: Resource,
    R: ResourceRepo<Item = RT>,
{
    let resource = state
        .resource_repo
        .get_resource(&sending_gesture.resource)
        .await
        .map_err(|e| (e.status_code(), Json(e.into())))?;

    let receiving_server =
        Uri::try_from(sending_gesture.share_with.get_server_url()).expect("Invalid share_with!");
    
    tracing::debug!("Sending share to: \n {:?}", receiving_server);

    let provider_id: ProviderId = Uuid::new_v4().to_string().into();

    // FIXME
    let protocol = state
        .supported_protocols
        .iter()
        .filter_map(|protocol| {
            if protocol
                .supported_resource_types()
                .contains(&resource.resource_type())
            {
                protocol
                    .share_resource(&provider_id, &sending_gesture.permissions)
                    .ok()
            } else {
                None
            }
        })
        .reduce(|acc, protocol| acc.merge(protocol))
        .expect("No transfer protocol supported for this resource");

    let sender: OcmAddress = format!("{}@{}", &user.id, ocm_server_address)
        .try_into()
        .expect("Invalid OCM Address");

    let receiving_server = discover(&state.client, &receiving_server)
        .await
        .map_err(|e| (e.status_code(), Json(e.into())))?;

    tracing::debug!("Discovered Receiving Server: \n {:?}", receiving_server);

    let (new_share, share_response) = opencloudmesh::share::send_share(
        &state.client,
        provider_id.clone().into(),
        sender,
        &receiving_server,
        sending_gesture.share_with,
        &resource,
        protocol,
    )
    .await
    .map_err(|e| (e.status_code(), Json(e.into())))?;

    tracing::debug!("Sucessfully sent new share: \n {:?}", share_response);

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
            // FIXME shouldn't be necessary to hardcode "/api"
            HeaderValue::try_from(format!(
                "{}://{ocm_server_address}/api{OUTBOX_ROUTE}/{}",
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
    Extension(user): Extension<User>,
    Path(provider_id): Path<String>,
) -> Result<impl IntoResponse, impl IntoResponse>
where
    S: ReceivedShareRepo,
    SS: SentShareRepo<ResourceType = RT>,
    RT: Resource,
    R: ResourceRepo<Item = RT>,
{
    let (share, _) = state
        .sent_shares
        .get(&provider_id)
        .await
        .map_err(|e| (e.status_code(), Json(e)))?;

    if user.id == share.sender.get_identifier() {
        let receiving_server_address =
            Uri::try_from(share.share_with.get_server_url()).expect("Invalid share_with!");
        if let Ok(discovery) = discover(&state.client, &receiving_server_address).await {
            let notification = NewNotification {
                notification_type: "SHARE_UNSHARED".to_string(),
                resource_type: share.resource_type,
                provider_id: share.provider_id,
                // TODO include values necessary for Nextcloud compatibility
                notification: None,
            };
            // the notification is optional, therefore failures can be ignored
            let _ = send_notification(&state.client, &discovery, notification).await;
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
