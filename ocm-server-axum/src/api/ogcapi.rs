// SPDX-FileCopyrightText: 2026 Matthias Kraus <info@opengeomesh.org>
//
// SPDX-License-Identifier: LGPL-3.0-or-later

use std::{
    convert::Infallible,
    pin::Pin,
    task::{Context, Poll},
};

use axum::{
    Extension, Json, RequestExt, Router,
    extract::{OriginalUri, Request, State},
    response::{IntoResponse, Response},
    routing::get,
};
use http::{
    HeaderValue, Method, StatusCode,
    header::{AUTHORIZATION, COOKIE, SET_COOKIE},
};
use hyper_rustls::HttpsConnectorBuilder;
use hyper_util::client::legacy::Client;
use ocm_drivers::protocols::opengeomesh::OpenGeoMeshProperties;
use ocm_types::error::{Error, ValidationError};
use ogcapi_proxy::CollectionProxy;
use ogcapi_types::common::{
    Collection, Collections, Link,
    link_rel::{CONFORMANCE, DATA, ITEMS, SELF, SERVICE_DESC},
    media_type::{GEO_JSON, JSON, OPEN_API_JSON},
};
use opencloudmesh::{
    common::HttpClient,
    discovery::discover,
    drivers::{shares::ReceivedShareRepo, users::User},
    notifications::send_notification,
};
use serde::de::Deserialize;
use serde_json::{Map, json};
use tower::Service;
use tower_allowed_hosts::Host;

pub fn ogcapi<R: ReceivedShareRepo + 'static>(
    received_shares: R,
    http_client: impl HttpClient + Clone + Send + Sync + 'static,
) -> Router {
    let collection_service = ReceivedOgcApiCollections {
        received_shares: received_shares.clone(),
        http_client,
    };

    Router::new()
        .route("/", get(get_root))
        .route("/api", get(get_api::<R>))
        // .route("/capabilies", get(get_capabilities))
        .route("/collections", get(get_collections::<R>))
        .with_state(received_shares)
        .nest_service("/collections/", collection_service)
}

async fn get_root(
    OriginalUri(path): OriginalUri,
    Extension(_): Extension<User>,
    Extension(_): Extension<User>,
    Extension(Host(ocm_server_address)): Extension<Host>,
) -> impl IntoResponse {
    // FIXME get scheme from config
    let base_path = format!("http://{ocm_server_address}{path}");
    Json(ogcapi_types::common::LandingPage {
        title: Some("Some title".to_string()),
        description: Some("description".to_string()),
        attribution: Some("attribution".to_string()),
        links: vec![
            Link {
                href: base_path.clone(),
                rel: SELF.to_string(),
                r#type: Some(JSON.to_string()),
                hreflang: None,
                title: Some("This document as JSON".to_string()),
                length: None,
            },
            Link {
                href: base_path.clone() + "collections",
                rel: DATA.to_string(),
                r#type: Some(JSON.to_string()),
                hreflang: None,
                title: Some("List of available collections".to_string()),
                length: None,
            },
            Link {
                href: base_path.clone() + "conformance",
                rel: CONFORMANCE.to_string(),
                r#type: Some(JSON.to_string()),
                hreflang: None,
                title: Some("Implemented OGC API conformance classes".to_string()),
                length: None,
            },
            Link {
                href: base_path + "api",
                rel: SERVICE_DESC.to_string(),
                r#type: Some(OPEN_API_JSON.to_string()),
                hreflang: None,
                title: Some("API description of this service".to_string()),
                length: None,
            },
        ],
        ..Default::default()
    })
}

async fn get_api<R>(
    State(_received_shares): State<R>,
    OriginalUri(_path): OriginalUri,
    Extension(_user): Extension<User>,
    Extension(Host(_ocm_server_address)): Extension<Host>,
) -> impl IntoResponse
where
    R: ReceivedShareRepo,
{
    // TODO construct OpenAPI Spec based on layers accessible to the authenticated user
    Json(json!({}))
}

async fn get_collections<R>(
    State(received_shares): State<R>,
    OriginalUri(path): OriginalUri,
    Extension(user): Extension<User>,
    Extension(Host(ocm_server_address)): Extension<Host>,
) -> impl IntoResponse
where
    R: ReceivedShareRepo,
{
    let recipient = format!("{}@{ocm_server_address}", user.id)
        .try_into()
        .unwrap();
    let shares = received_shares.get_by_recipient(&recipient).await.unwrap();
    // FIXME get scheme from parent
    let scheme = "http";
    let collection_vec: Vec<Collection> = shares
        .into_iter()
        .filter_map(|(share, protocol)| {
            if let Some(share_protocol) = protocol.additional_protocols.get("opengeomesh") {
                let protocol_properties: OpenGeoMeshProperties =
                    OpenGeoMeshProperties::deserialize(share_protocol).ok()?;
                // FIXME nicer collection_ids
                let collection_id =
                    format!("{}@{}", share.provider_id, share.sending_server().as_ref());
                Some(Collection {
                    id: collection_id.clone(),
                    title: Some(share.name.to_owned()),
                    description: share.description.to_owned(),
                    links: vec![
                        Link {
                            href: format!("{scheme}://{ocm_server_address}{path}/{collection_id}"),
                            rel: SELF.to_owned(),
                            r#type: Some(JSON.to_owned()),
                            hreflang: None,
                            title: None,
                            length: None,
                        },
                        Link {
                            href: format!(
                                "{scheme}://{ocm_server_address}{path}/{collection_id}/items"
                            ),
                            rel: ITEMS.to_owned(),
                            r#type: Some(GEO_JSON.to_owned()),
                            hreflang: None,
                            title: None,
                            length: None,
                        },
                    ],
                    additional_properties: Map::from_iter(vec![(
                        "permissions".to_string(),
                        json!(protocol_properties.permissions)
                    )]),
                    ..Default::default()
                })
            } else {
                None
            }
        })
        .collect();

    let collections = Collections {
        links: vec![],
        // FIXME now
        time_stamp: None,
        number_matched: Some(collection_vec.len() as u64),
        number_returned: Some(collection_vec.len() as u64),
        collections: collection_vec,
        crs: vec![],
    };

    Json(collections)
}

#[derive(Clone)]
struct ReceivedOgcApiCollections<
    R: ReceivedShareRepo + 'static,
    C: HttpClient + 'static + Clone + Send + Sync,
> {
    received_shares: R,
    http_client: C,
}

impl<R: ReceivedShareRepo, C: HttpClient + Clone + Send + Sync> Service<Request>
    for ReceivedOgcApiCollections<R, C>
{
    type Response = Response;

    type Error = Infallible;

    type Future = Pin<Box<dyn Future<Output = Result<Self::Response, Self::Error>> + Send>>;

    fn poll_ready(&mut self, _cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        Poll::Ready(Ok(()))
    }

    fn call(&mut self, req: Request) -> Self::Future {
        let this = self.clone();

        // Drop sensitive headers
        let (mut parts, body) = req.into_parts();
        parts.headers.remove(AUTHORIZATION);
        parts.headers.remove(COOKIE);
        parts.headers.remove(SET_COOKIE);
        let mut req = Request::from_parts(parts, body);

        #[cfg(feature = "tracing")]
        tracing::trace!("Received request for ogcapi: {:?}", &req);

        Box::pin(async move {
            let Extension(user) = req
                .extract_parts::<Extension<User>>()
                .await
                .expect("This Service requires an authenticated user");

            let Extension(Host(ocm_server_address)) = req
                .extract_parts::<Extension<Host>>()
                .await
                .expect("This Service requires the Hostname of this Server");

            let collection_id = req.uri().path().split('/').nth(1).unwrap();

            let Some((provider_id, sending_server_uri)) = collection_id.rsplit_once('@') else {
                return Ok((
                    StatusCode::NOT_ACCEPTABLE,
                    Json(Error {
                        message: "INVALID_COLLECTION_ID".to_string(),
                        validation_errors: vec![ValidationError {
                            name: None,
                            message: Some(
                                "collection ids should be <providerid>@<sending-server>"
                                    .to_string(),
                            ),
                        }],
                    }),
                )
                    .into_response());
            };

            let (share, protocols) = match this
                .received_shares
                .get(sending_server_uri.into(), provider_id)
                .await
            {
                Ok(s) => s,
                Err(e) => return Ok((e.status_code(), Json(Error::from(e))).into_response()),
            };

            let recipient = format!("{}@{ocm_server_address}", user.id)
                .try_into()
                .unwrap();
            if share.share_with != recipient {
                return Ok((
                    StatusCode::NOT_FOUND,
                    Json(Error {
                        message: "SHARE_NOT_FOUND".to_string(),
                        validation_errors: vec![],
                    }),
                )
                    .into_response());
            }

            let protocol_properties: OpenGeoMeshProperties = match protocols
                .additional_protocols
                .get("opengeomesh")
                .and_then(|p| p.as_object())
                .and_then(|p| p.try_into().ok())
            {
                Some(p) => p,
                None => {
                    return Ok((
                        StatusCode::BAD_GATEWAY,
                        Json(Error {
                            message: "PROTOCOL_ERROR".to_string(),
                            validation_errors: vec![],
                        }),
                    )
                        .into_response());
                }
            };

            if req.uri().path().ends_with(collection_id) && req.method() == Method::DELETE {
                // delete the received share if there is a delete request which is not
                // targeted to a sub-path
                let _ = this
                    .received_shares
                    .remove(sending_server_uri.into(), provider_id)
                    .await;

                if let Ok(sending_server) =
                    discover(&this.http_client, &sending_server_uri.parse().unwrap()).await
                {
                    let _ = send_notification(
                        &this.http_client,
                        &sending_server,
                        ocm_types::notification::NewNotification {
                            notification_type: "SHARE_DECLINED".to_string(),
                            resource_type: share.resource_type,
                            provider_id: provider_id.to_string(),
                            ..Default::default()
                        },
                    )
                    .await;
                } else {
                    #[cfg(feature = "tracing")]
                    tracing::warn!(
                        "Failed to discover sending server to notify on deleted received share"
                    )
                };

                return Ok((StatusCode::NO_CONTENT,).into_response());
            };

            // TODO Try to reuse connector and client
            let connector = HttpsConnectorBuilder::new()
                .with_webpki_roots()
                // TODO respect https_fallback config?
                .https_or_http()
                .enable_http1()
                .enable_http2()
                .build();

            let client = Client::builder(hyper_util::rt::TokioExecutor::new())
                .pool_idle_timeout(std::time::Duration::from_secs(60))
                .pool_max_idle_per_host(32)
                .retry_canceled_requests(true)
                .set_host(true)
                .build(connector);

            let collection_proxy = CollectionProxy::new_with_client(
                format!("/{collection_id}"),
                protocol_properties.uri.clone(),
                client,
            );

            #[cfg(feature = "tracing")]
            tracing::trace!(
                "Forwarding request to {}: {:?}",
                collection_proxy.target(),
                &req
            );
            // SECUIRITY: logging BEFORE! adding the secret

            let secret = protocol_properties.shared_secret;
            req.headers_mut().insert(
                AUTHORIZATION,
                HeaderValue::try_from(format!("Bearer {secret}")).unwrap(),
            );

            collection_proxy.handle_request(req).await
        })
    }
}
