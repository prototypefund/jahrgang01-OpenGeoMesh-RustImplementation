use axum::{
    Extension, Json, Router,
    extract::{OriginalUri, Path, Request, State},
    response::IntoResponse,
    routing::get,
};
use http::{StatusCode, Uri};
use ocm_types::error::{Error, ValidationError};
use ogcapi_proxy::CollectionProxy;
use ogcapi_types::common::{link_rel::{ITEMS, SELF}, media_type::{GEO_JSON, JSON}, Collection, Collections, Link};
use opencloudmesh::{
    discovery::discover,
    drivers::{shares::ShareRepo, users::User},
};
use tower_allowed_hosts::Host;

use crate::http_client::ReqwestClient;

pub fn ogcapi<R: ShareRepo + 'static>(received_shares: R) -> Router {
    Router::new()
        .route("/collections", get(get_collections::<R>))
        .route("/collections/{collection_id}", get(get_collection::<R>))
        .with_state(received_shares)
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
                let collection_id = format!("{}@{}", share.provider_id, share.sending_server().as_ref());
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
                            href: format!("{scheme}://{ocm_server_address}{path}/{collection_id}/items"),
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

// FIXME this must be refactored to a service or layer
// to support sub-paths like /collections/{id}/items
async fn get_collection<R>( 
    State(received_shares): State<R>,
    Extension(user): Extension<User>,
    Extension(Host(ocm_server_address)): Extension<Host>,
    Path(collection_id): Path<String>,
    req: Request,
) -> Result<impl IntoResponse, impl IntoResponse>
where
    R: ShareRepo,
{
    let Some((provider_id, sending_server_uri)) = collection_id.rsplit_once('@') else {
        return Err((
            StatusCode::NOT_ACCEPTABLE,
            Json(Error {
                message: "INVALID_COLLECTION_ID".to_string(),
                validation_errors: vec![ValidationError {
                    name: None,
                    message: Some(
                        "collection ids should be <providerid>@<sending-server>".to_string(),
                    ),
                }],
            }),
        )
            .into_response());
    };

    let share = received_shares
        .get(sending_server_uri.into(), provider_id)
        .await
        .map_err(|e| (e.status_code(), Json(Error::from(e))).into_response())?;

    let recipient = format!("{}@{ocm_server_address}", user.id)
        .try_into()
        .unwrap();
    if share.share_with != recipient {
        return Err((
            StatusCode::NOT_FOUND,
            Json(Error {
                message: "SHARE_NOT_FOUND".to_string(),
                validation_errors: vec![],
            }),
        )
            .into_response());
    }

    let protocol_uri: Uri = share.protocol.additional_protocols.get("opengeomesh").ok_or(
        (
            StatusCode::BAD_REQUEST,
            Json(Error {
                message: "ACCESS_UNSUPPORTED".to_string(),
                validation_errors: vec![ValidationError {
                    name: None,
                    message: Some("Share was found but can't be accessed via OGC API".to_string())
                }],
            })
        ).into_response()
    )?.get("uri").ok_or(
        (
            StatusCode::BAD_GATEWAY,
            Json(Error {
                message: "MISSING_SHARE_URI".to_string(),
                validation_errors: vec![ValidationError {
                    name: None,
                    message: Some("Share was found but can't be accessed as no URI for access was provided".to_string())
                }],
            })
        ).into_response()
    )?.as_str().unwrap().parse().map_err(|e: http::uri::InvalidUri|
        (
            StatusCode::BAD_GATEWAY,
            Json(Error {
                message: "INVALID_SHARE_URI".to_string(),
                validation_errors: vec![ValidationError {
                    name: None,
                    message: Some(e.to_string())
                }],
            })
        ).into_response()
    )?;

    // FIXME store access details for received share to avoid this discovery step
    let collection_endpoint = if protocol_uri.scheme().is_none() {
        let sending_server = discover(&ReqwestClient, &sending_server_uri.parse().unwrap(), true)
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

    let collection_proxy =
        CollectionProxy::new(format!("/collections/{collection_id}"), collection_endpoint);

    Ok(collection_proxy.handle_request(req).await)
}
