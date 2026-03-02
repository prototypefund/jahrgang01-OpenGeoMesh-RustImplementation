// SPDX-FileCopyrightText: 2026 Matthias Kraus <info@opengeomesh.org>
//
// SPDX-License-Identifier: LGPL-3.0-or-later

use axum::{Extension, Json, Router, extract::State, response::IntoResponse, routing::get};
use base64::Engine;
use ed25519_dalek::pkcs8::EncodePublicKey;
use ed25519_dalek::pkcs8::spki::der::pem::LineEnding;
use jsonwebtoken::jwk::{AlgorithmParameters, CommonParameters, Jwk, JwkSet, KeyAlgorithm};
use ocm_types::discovery::{Capability, Criterium, Discovery, PublicKey, Resource};
use opencloudmesh::discovery::{DISCOVERY_ENDPOINT, LEGACY_DISCOVERY_ENDPOINT};
use tower_allowed_hosts::Host;
#[cfg(feature = "tracing")]
use tracing::instrument;

use crate::http_signatures::key_provider;

#[derive(Debug, Clone)]
pub struct AppState {
    scheme: &'static str,
    require_signature: bool,
    public_key_pem: Option<String>,
    public_key_jwk_x: Option<String>,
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
    let (public_key_pem, public_key_jwk_x) = if require_signature {
        let public_key = key_provider::get_or_create_secret_key()
            .await
            .map_err(|e| e.to_string())
            .expect("Failed to get key for signatures")
            .verifying_key();
        (
            Some(
                public_key
                    .to_public_key_pem(LineEnding::LF)
                    .expect("Failed to PEM encode public key"),
            ),
            Some(base64::prelude::BASE64_URL_SAFE_NO_PAD.encode(public_key.as_bytes())),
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
            public_key_jwk_x,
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
        .public_key_jwk_x
        .map(|key_x| {
            vec![Jwk {
                common: CommonParameters {
                    public_key_use: Some(jsonwebtoken::jwk::PublicKeyUse::Signature),
                    key_operations: None,
                    key_algorithm: Some(KeyAlgorithm::EdDSA),
                    key_id: Some(format!("{scheme}://{fqdn}/.well-known/ocm#signature")),
                    x509_url: None,
                    x509_chain: None,
                    x509_sha1_fingerprint: None,
                    x509_sha256_fingerprint: None,
                },
                algorithm: AlgorithmParameters::OctetKeyPair(
                    jsonwebtoken::jwk::OctetKeyPairParameters {
                        key_type: jsonwebtoken::jwk::OctetKeyPairType::OctetKeyPair,
                        curve: jsonwebtoken::jwk::EllipticCurve::Ed25519,
                        x: key_x,
                    },
                ),
            }]
        })
        .unwrap_or(vec![]);

    let jwks = JwkSet { keys };

    Json(jwks)
}
