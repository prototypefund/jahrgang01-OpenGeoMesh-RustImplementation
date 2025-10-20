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
use http::{header::{AUTHORIZATION, COOKIE, SET_COOKIE}, StatusCode, Uri};
use ocm_types::{
    error::{Error, ValidationError},
    share::NewShare,
};
use ogcapi_proxy::CollectionProxy;
use ogcapi_types::common::{
    link_rel::{CONFORMANCE, DATA, ITEMS, SELF, SERVICE_DESC}, media_type::{GEO_JSON, JSON, OPEN_API_JSON}, Collection, Collections, Link
};
use opencloudmesh::{
    discovery::discover,
    drivers::{shares::ShareRepo, users::User},
};
use serde_json::json;
use tower::Service;
use tower_allowed_hosts::Host;

use crate::http_client::ReqwestClient;

pub fn ogcapi<R: ShareRepo + 'static>(received_shares: R) -> Router {
    let collection_service = OgcApiCollection {
        received_shares: received_shares.clone(),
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
    R: ShareRepo,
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
    R: ShareRepo,
{
    let recipient = format!("{}@{ocm_server_address}", user.id)
        .try_into()
        .unwrap();
    let shares = received_shares.get_by_recipient(&recipient).await.unwrap();
    // FIXME get scheme from parent
    let scheme = "http";
    let collection_vec: Vec<Collection> = shares
        .into_iter()
        .filter_map(|share| {
            if share
                .protocol
                .additional_protocols
                .contains_key("opengeomesh")
            {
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
struct OgcApiCollection<R: ShareRepo + 'static> {
    received_shares: R,
}

impl<R: ShareRepo> Service<Request> for OgcApiCollection<R> {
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

            let share = match this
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

            let collection_proxy = match get_collection_proxy(collection_id, &share).await {
                Ok(c) => c,
                Err(e) => return Ok(e),
            };

            collection_proxy.handle_request(req).await
        })
    }
}

async fn get_collection_proxy(
    collection_id: &str,
    share: &NewShare,
) -> Result<CollectionProxy, Response> {
    let protocol_uri: Uri = get_protocol_uri(share, "opengeomesh")
        .ok_or(
            (
                StatusCode::BAD_REQUEST,
                Json(Error {
                    message: "MISSING_SHARE_URI".to_string(),
                    validation_errors: vec![ValidationError {
                    name: None,
                    message: Some(
                        "Share was found but doesn't provide a uri to access it via opengeomesh"
                            .to_string(),
                    ),
                }],
                }),
            )
                .into_response(),
        )?
        .parse()
        .map_err(|e: http::uri::InvalidUri| {
            (
                StatusCode::BAD_GATEWAY,
                Json(Error {
                    message: "INVALID_SHARE_URI".to_string(),
                    validation_errors: vec![ValidationError {
                        name: None,
                        message: Some(e.to_string()),
                    }],
                }),
            )
                .into_response()
        })?;

    // FIXME store access details for received share to avoid this discovery step
    let collection_endpoint = if protocol_uri.scheme().is_none() {
        let sending_server = discover(
            &ReqwestClient,
            &share.sending_server().as_ref().parse().unwrap(),
            true,
        )
        .await
        .map_err(|e| (e.status_code(), Json(Error::from(e))).into_response())?;
        let protocol_endpoint = sending_server
            .resource_types
            .iter()
            .find_map(|resource_type| {
                if resource_type.name == "ogcapi" {
                    resource_type
                        .protocols
                        .iter()
                        .find_map(|(protocol, protocol_endpoint)| {
                            if protocol == "opengeomesh" {
                                Some(protocol_endpoint.to_string())
                            } else {
                                None
                            }
                        })
                } else {
                    None
                }
            })
            .ok_or(
                (
                    StatusCode::BAD_GATEWAY,
                    Json(Error {
                        message: "INVALID_SHARE_URI".to_string(),
                        validation_errors: vec![ValidationError {
                            name: None,
                            message: Some("Sending Server does not provide an endpoint for opengeomesh protocol to use with relative share uri.".to_string()),
                        }],
                    }),
                )
                    .into_response(),
            )?;
        // TODO proper url concatenation
        format!(
            "{}{}/{}",
            sending_server.end_point, protocol_endpoint, protocol_uri
        )
    } else {
        protocol_uri.to_string()
    };
    let collection_proxy = CollectionProxy::new(format!("/{collection_id}"), collection_endpoint);
    dbg!(&collection_proxy);
    Ok(collection_proxy)
}

fn get_protocol_uri<'a>(share: &'a NewShare, protocol: &str) -> Option<&'a str> {
    // Allow reading legacy protocol options for backward compatibility
    #[allow(deprecated)]
    if share.protocol.name == "multi" {
        share
            .protocol
            .additional_protocols
            .get(protocol)
            .inspect(|p| {
                dbg!(p);
            })
            .and_then(|protocol| protocol.get("uri"))
            .and_then(|endpoint| endpoint.as_str())
    } else if share.protocol.name == protocol
        && let Some(ref options) = share.protocol.options
    {
        options.get("uri").and_then(|u| u.as_str())
    } else {
        None
    }
}
