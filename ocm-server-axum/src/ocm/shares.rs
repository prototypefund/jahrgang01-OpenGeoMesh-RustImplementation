// SPDX-FileCopyrightText: 2026 Matthias Kraus <info@opengeomesh.org>
//
// SPDX-License-Identifier: LGPL-3.0-or-later

use std::sync::Arc;

use axum::{
    Extension, Json, Router, extract::State, response::IntoResponse,
    routing::post,
};
use http::{StatusCode, Uri};
use ocm_types::{
    discovery::Criterium,
    share::{NewShare, SendingServer, ShareCreationResponse},
};
use opencloudmesh::{
    common::HttpClient,
    discovery::discover,
    drivers::{protocols::Protocol, shares::ReceivedShareRepo, users::UserRepo},
    share::{ReceiveShareError, SHARE_ENDPOINT, receive_share},
};

#[derive(Clone)]
pub struct AppState<C: HttpClient + Send + Sync + Clone, S: ReceivedShareRepo, U: UserRepo> {
    client: C,
    shares: S,
    users: U,
    require_signature: bool,
    supported_protocols: Arc<Vec<Box<dyn Protocol>>>,
    base_url: Uri,
}

pub fn receiving_server<
    C: HttpClient + Send + Sync + Clone + 'static,
    S: ReceivedShareRepo + 'static,
    U: UserRepo + 'static,
>(
    client: C,
    shares: S,
    users: U,
    require_signature: bool,
    supported_protocols: Arc<Vec<Box<dyn Protocol>>>,
    base_url: Uri,
) -> Router {
    let state = AppState {
        client,
        shares,
        users,
        require_signature,
        supported_protocols,
        base_url
    };
    Router::new()
        .route(SHARE_ENDPOINT, post(handler))
        .with_state(state)
}

pub async fn handler<C: HttpClient + Send + Sync + Clone, S: ReceivedShareRepo, U: UserRepo>(
    State(state): State<AppState<C, S, U>>,
    authenticated_sending_server: Option<Extension<SendingServer>>,
    Json(new_share): Json<NewShare>,
) -> Result<(StatusCode, Json<ShareCreationResponse>), impl IntoResponse> {
    let uri = new_share.sending_server().as_ref().parse().unwrap();

    let discovery = discover(&state.client, &uri).await.map_err(|_| {
        (
            StatusCode::BAD_GATEWAY,
            Json(ReceiveShareError::InvalidSender(
                "Failed to discover SendingServer".to_string(),
            )),
        )
    })?;

    let res = receive_share(
        &state.shares,
        &state.users,
        &state.base_url.host().unwrap(),
        new_share,
        if state.require_signature {
            vec![Criterium::MustUseHttpSig]
        } else {
            vec![]
        },
        &state.supported_protocols,
        &discovery,
        authenticated_sending_server.map(|s| s.0),
    )
    .await
    .map_err(|e| (e.status_code(), Json(e)))
    .map(|resp| (StatusCode::CREATED, Json(resp)));
    println!("{:?}", &res);
    println!("{:?}", &state.shares);
    res
}
