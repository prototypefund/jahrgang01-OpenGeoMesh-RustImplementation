// SPDX-FileCopyrightText: 2026 Matthias Kraus <info@opengeomesh.org>
//
// SPDX-License-Identifier: LGPL-3.0-or-later

use axum::{Extension, Json, Router, extract::State, response::IntoResponse, routing::get};
use jsonwebtoken::jwk::{Jwk, JwkSet};
use ocm_types::discovery::{Capability, Criterium, Discovery, PublicKey, Resource};
use opencloudmesh::discovery::{DISCOVERY_ENDPOINT, LEGACY_DISCOVERY_ENDPOINT};
use tower_allowed_hosts::Host;
#[cfg(feature = "tracing")]
use tracing::instrument;

use crate::http_signatures::key_provider::{
    AlgorithmName, get_or_create_secret_key, get_public_key_jwk, get_public_key_pem,
};

#[derive(Debug, Clone)]
pub struct AppState {
    scheme: &'static str,
    require_signature: bool,
    public_key_pem: Option<String>,
    public_key_jwk: Option<Jwk>,
    resource_types: Vec<Resource>,
}

/// Following RFC 8615, this endpoint returns the properties and
/// capabilities offered by an OCM Server. This endpoint is to be served at
/// the OCM server's FQDN, e.g. as in
/// `https://my-cloud-storage.org/.well-known/ocm`. See [OCM API
/// Discovery](https://github.com/cs3org/OCM-API/blob/develop/IETF-RFC.md#ocm-api-discovery)
/// capabilities offered by an OCM Server. This endpoint MUST be
/// served at the OCM Server's root FQDN, e.g. as in
/// `https://my-cloud-storage.org/.well-known/ocm`. See [OCM API Discovery](https://github.com/cs3org/OCM-API/blob/develop/IETF-RFC.md#ocm-api-discovery)
/// for more details.
#[cfg_attr(feature = "tracing", instrument)]
pub async fn discovery(
    scheme: &'static str,
    require_signature: bool,
    resource_types: Vec<Resource>,
) -> Router {
    let (public_key_pem, public_key_jwk) = if require_signature {
        #[cfg(not(feature = "nextcloud-hacks"))]
        let algorithm = AlgorithmName::Ed25519;
        #[cfg(feature = "nextcloud-hacks")]
        let algorithm = AlgorithmName::Rsa;

        let public_key = get_or_create_secret_key(&algorithm)
            .await
            .expect("Failed to get secret key")
            .public_key();
        (
            get_public_key_pem(&public_key).ok(),
            get_public_key_jwk(&public_key, None).ok(),
        )
    } else {
        (None, None)
    };
    Router::new()
        .route(DISCOVERY_ENDPOINT, get(handler))
        .route(LEGACY_DISCOVERY_ENDPOINT, get(handler))
        .route(
            format!("{LEGACY_DISCOVERY_ENDPOINT}/").as_str(),
            get(handler),
        )
        .route("/.well-known/jwks.json", get(jwks_handler))
        .with_state(AppState {
            scheme,
            require_signature,
            public_key_pem,
            public_key_jwk,
            resource_types,
        })
}

pub async fn handler(
    Extension(Host(fqdn)): Extension<Host>,
    State(state): State<AppState>,
) -> impl IntoResponse {
    let (scheme, require_signature) = (state.scheme, state.require_signature);
    let discovery = Discovery {
        enabled: true,
        api_version: "1.2.1-wip".to_string(),
        end_point: format!("{scheme}://{fqdn}"),
        // resources as provided by nextcloud
        // TODO derive from available ResourceRepos and Protocols
        resource_types: state.resource_types,
        capabilities: Some(vec![Capability::ProtocolObject, Capability::Notifications]),
        criteria: if require_signature {
            Some(vec![Criterium::HttpRequestSignatures])
        } else {
            None
        },
        #[allow(deprecated)] // Allow usage of deprecated field for backwards compatibility
        public_key: if state.public_key_pem.is_some() {
            Some(PublicKey {
                // FIXME must be identical to current discovery endpoint
                key_id: format!("{scheme}://{fqdn}/.well-known/ocm#signature"),
                public_key_pem: state.public_key_pem.unwrap().clone(),
            })
        } else {
            None
        },
        ..Default::default()
    };
    Json(discovery)
}

pub async fn jwks_handler(
    Extension(Host(fqdn)): Extension<Host>,
    State(state): State<AppState>,
) -> impl IntoResponse {
    let scheme = state.scheme;
    let keys = state
        .public_key_jwk
        .map(|mut key_x| {
            key_x.common.key_id = Some(format!("{scheme}://{fqdn}/.well-known/ocm#signature"));
            vec![key_x]
        })
        .unwrap_or(vec![]);

    let jwks = JwkSet { keys };

    Json(jwks)
}
