// SPDX-FileCopyrightText: 2026 Matthias Kraus <info@opengeomesh.org>
//
// SPDX-License-Identifier: LGPL-3.0-or-later

use std::{collections::HashMap, sync::Arc};

use axum::Router;
use http::Uri;
use ocm_types::common::ShareType;
use opencloudmesh::{
    common::HttpClient,
    drivers::protocols::Protocol,
    drivers::{
        resources::ResourceRepo,
        shares::{ReceivedShareRepo, SentShareRepo},
        users::UserRepo,
    },
};

use crate::http_signatures::validation_layer::OcmSignatureValidationLayer;

/// Provide properties and capabilities offered by an OCM server.
pub mod discovery;
/// Optional Notifications can used to inform the other party about a change
// that concerns a previously known entity, such as a Share or a trusted User.
// See [Share Acceptance Notification](https://github.com/cs3org/OCM-API/blob/develop/IETF-RFC.md#share-acceptance-notification)
// for more details.
pub mod notifications;
/// Notify a Receiving Server that a new Share has been created.
/// See [Share Creation Notification](https://github.com/cs3org/OCM-API/blob/develop/IETF-RFC.md#share-creation-notification)
/// for more details.
pub mod shares;

pub async fn setup_ocm_router<
    C: HttpClient + Send + Sync + Clone + 'static,
    S: ReceivedShareRepo + 'static,
    SS: SentShareRepo + 'static,
    U: UserRepo + 'static,
    R: ResourceRepo + 'static,
>(
    client: C,
    received_shares: S,
    sent_shares: SS,
    users: U,
    resource_repo: R,
    require_signature: bool,
    scheme: &'static str,
    supported_protocols: Arc<Vec<Box<dyn Protocol>>>,
) -> Router {
    Router::new()
        .merge(
            discovery::discovery(
                scheme,
                require_signature,
                provided_resources_and_protocols(&resource_repo, &supported_protocols),
            )
            .await,
        )
        .merge(
            shares::receiving_server(
                client,
                received_shares.clone(),
                users.clone(),
                require_signature,
                supported_protocols.clone(),
            )
            .layer(OcmSignatureValidationLayer(Arc::new(
                Uri::try_from("http://localhost:3000").unwrap(),
            ))),
        )
        .merge(
            notifications::notifications(sent_shares.clone(), received_shares.clone()).layer(
                OcmSignatureValidationLayer(Arc::new(
                    Uri::try_from("http://localhost:3000").unwrap(),
                )),
            ),
        )
}

fn provided_resources_and_protocols(
    resource_repo: &impl ResourceRepo,
    supported_protocols: &Vec<Box<dyn Protocol>>,
) -> Vec<ocm_types::discovery::Resource> {
    resource_repo
        .resource_types()
        .iter()
        .map(|resource_type| {
            // FIXME filter for protocols supporting given resource
            let protocols = supported_protocols.iter().flat_map(|protocol| {
                [protocol.access_properties(), protocol.receive_preferences()]
            });

            ocm_types::discovery::Resource {
                name: resource_type.to_string(),
                share_types: vec![ShareType::User],
                protocols: HashMap::from_iter(protocols),
            }
        })
        .collect()
}
