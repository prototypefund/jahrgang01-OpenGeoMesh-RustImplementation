// SPDX-FileCopyrightText: 2026 Matthias Kraus <info@opengeomesh.org>
//
// SPDX-License-Identifier: LGPL-3.0-or-later

use std::{collections::HashMap, str::FromStr, sync::Arc};

use axum::Router;
use http::{Uri, uri::{InvalidUri, Scheme}};
use ocm_types::common::ShareType;
use opencloudmesh::{
    common::HttpClient,
    drivers::protocols::Protocol,
    drivers::{
        shares::{ReceivedShareRepo, SentShareRepo},
        users::UserRepo,
    },
};

use crate::http_signatures::{OcmSigningKey, validation_layer::OcmSignatureValidationLayer};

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
>(
    client: C,
    received_shares: S,
    sent_shares: SS,
    users: U,
    resource_types: &[&str],
    signing_key: Option<&OcmSigningKey>,
    require_signature: bool,
    base_url: Uri,
    supported_protocols: Arc<Vec<Box<dyn Protocol>>>,
) -> Result<Router, InvalidUri> {
    let base_url = base_url;
    let http_scheme = Arc::new(base_url.scheme().cloned().unwrap_or(Scheme::from_str("https").unwrap()));
    Ok(Router::new()
        .merge(
            discovery::discovery(
                &base_url,
                signing_key,
                require_signature,
                provided_resources_and_protocols(resource_types, &supported_protocols),
            )
            .await,
        )
        .merge(
            shares::receiving_server(
                client.clone(),
                received_shares.clone(),
                users.clone(),
                require_signature,
                supported_protocols.clone(),
                base_url
            )
            .layer(OcmSignatureValidationLayer::new(
                http_scheme.clone(),
                client.clone(),
            )),
        )
        .merge(
            notifications::notifications(sent_shares.clone(), received_shares.clone())
                .layer(OcmSignatureValidationLayer::new(http_scheme, client)),
        ))
}

fn provided_resources_and_protocols(
    resource_types: &[&str],
    supported_protocols: &Vec<Box<dyn Protocol>>,
) -> Vec<ocm_types::discovery::Resource> {
    resource_types
        .iter()
        .filter_map(|resource_type| {
            let protocols = supported_protocols
                .iter()
                .filter(|protocol| protocol.supported_resource_types().contains(resource_type))
                .flat_map(|protocol| {
                    [protocol.access_properties(), protocol.receive_preferences()]
                });

            let resource = ocm_types::discovery::Resource {
                name: resource_type.to_string(),
                share_types: vec![ShareType::User],
                protocols: HashMap::from_iter(protocols),
            };

            if resource.protocols.is_empty() {
                None
            } else {
                Some(resource)
            }
        })
        .collect()
}
