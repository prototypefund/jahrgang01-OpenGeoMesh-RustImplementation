use axum::{extract::State, response::IntoResponse, routing::get, Extension, Json, Router};
use ogcapi_types::common::{Collection, Collections};
use opencloudmesh::drivers::{shares::ShareRepo, users::User};
use tower_allowed_hosts::Host;

pub fn ogcapi<R: ShareRepo + 'static>(received_shares: R) -> Router {
    Router::new()
        .route("/collections", get(get_collections::<R>))
        .with_state(received_shares)
}

async fn get_collections<R>(
    State(received_shares): State<R>,
    Extension(user): Extension<User>,
    Extension(Host(ocm_server_address)): Extension<Host>,
) -> impl IntoResponse
where
    R: ShareRepo,
{
    let recipient = format!("{}@{ocm_server_address}", user.id).try_into().unwrap();
    let shares = received_shares.get_by_recipient(&recipient).await.unwrap();
    let collection_vec: Vec<Collection> = shares.into_iter()
        .filter_map(|share| {
            if share.protocol.additional_protocols.contains_key("opengeomesh") {
                Some(Collection{
                    // FIXME this should be something which is unique across providers
                    id: share.provider_id.to_owned(),
                    title: Some(share.name.to_owned()),
                    description: share.description.to_owned(),
                    ..Default::default()
                })
            }else{
                None
            }
            
        }).collect();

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
