// SPDX-FileCopyrightText: 2026 Matthias Kraus <info@opengeomesh.org>
//
// SPDX-License-Identifier: LGPL-3.0-or-later

//! This module provides functionality to resolve a public signing key based on a keyid URI
use std::str::FromStr;

use axum::response::IntoResponse;
use base64::Engine;
use base64::prelude::BASE64_URL_SAFE_NO_PAD;
use httpsig_hyper::prelude::AlgorithmName;
use httpsig_hyper::prelude::PublicKey;
use jsonwebtoken::jwk::EllipticCurve;

use jsonwebtoken::jwk::AlgorithmParameters;
use opencloudmesh::common::HttpClient;
use rsa::BoxedUint;

use super::sig_error_to_response;

use axum::Json;

use opencloudmesh::discovery::discover;

use jsonwebtoken::jwk::JwkSet;

use crate::http_client::ReqwestClient;

use http::Uri;

use http::Response;

pub(crate) async fn try_discover_public_key(
    algorithm_name: &httpsig_hyper::prelude::AlgorithmName,
    key_id: &str,
    allow_http_fallback: bool,
) -> Result<PublicKey, Response<axum::body::Body>> {
    #[cfg(feature = "tracing")]
    if allow_http_fallback {
        tracing::warn!("Discovering HTTP Signing Key with HTTP Fallback enabled!");
    }
    let fqdn = Uri::from_str(key_id).unwrap_or_else(|e| panic!("Invalid keyId '{key_id}' {e}"));

    // TODO pass in http client
    let client = ReqwestClient::new(None, allow_http_fallback).await;

    let jwks_uri = fqdn
        .authority()
        .map(|authority| format!("https://{authority}/.well-known/jwks.json"))
        .map(|uri| Uri::from_str(&uri).expect("Failed to construct JWKS URI"));

    if let Some(jwks_uri) = jwks_uri {
        let jwks: Result<JwkSet, String> = client.get(&jwks_uri).await.and_then(|response| {
            tracing::debug!("JWKS: {response}");
            serde_json::from_str(&response).map_err(|e| e.to_string())
        });
        let jwks = if allow_http_fallback && let Err(_) = jwks {
            let fallback_jwks_uri = fqdn
                .authority()
                .map(|authority| format!("http://{authority}/.well-known/jwks.json"))
                .map(|uri| Uri::from_str(&uri).expect("Failed to construct JWKS URI"))
                .unwrap();

            client.get(&fallback_jwks_uri).await.and_then(|response| {
                tracing::debug!("JWKS: {response}");
                serde_json::from_str(&response).map_err(|e| e.to_string())
            })
        } else {
            jwks
        };
        if let Ok(jwks) = jwks {
            let public_key = jwks.find(key_id).and_then(try_public_key_from_jwk);
            if let Some(public_key) = public_key {
                tracing::debug!("Resolved public key '{key_id}' via {jwks_uri}");
                return Ok(public_key);
            } else {
                tracing::warn!("Failed to find key_id '{key_id}' in jwks '{jwks:?}'!");
            }
        } else {
            tracing::error!("Failed to parse jwks response!");
        };
    };

    let sender_discovery = discover(&client, &fqdn)
        .await
        .map_err(|e| (e.status_code(), Json(ocm_types::error::Error::from(e))).into_response())?;

    dbg!(algorithm_name);
    // This just assumes the provided key matches the algorithm used for the signature
    let public_key = PublicKey::from_pem(
        algorithm_name,
        #[allow(deprecated)] // Allow usage of deprecated field for backwards compatibility
        &sender_discovery.public_key.unwrap().public_key_pem,
    )
    .map_err(sig_error_to_response)?;
    tracing::debug!("Resolved public key '{key_id}' via legacy discovery");
    Ok(public_key)
}

pub(crate) fn try_public_key_from_jwk(jwk: &jsonwebtoken::jwk::Jwk) -> Option<PublicKey> {
    match jwk.algorithm {
        AlgorithmParameters::OctetKeyPair(ref key_parameters) => {
            if key_parameters.curve == EllipticCurve::Ed25519 {
                let mut buffer = vec![];
                BASE64_URL_SAFE_NO_PAD
                    .decode_vec(&key_parameters.x, &mut buffer)
                    .unwrap();
                let key = PublicKey::from_bytes(&AlgorithmName::Ed25519, &buffer).unwrap();
                Some(key)
            } else {
                None
            }
        }
        AlgorithmParameters::RSA(ref key_parameters) => {
            let mut n_buffer = vec![];
            BASE64_URL_SAFE_NO_PAD
                .decode_vec(&key_parameters.n, &mut n_buffer)
                .unwrap();
            let mut e_buffer = vec![];
            BASE64_URL_SAFE_NO_PAD
                .decode_vec(&key_parameters.e, &mut e_buffer)
                .unwrap();
            let public_rsa_key = rsa::RsaPublicKey::new(
                BoxedUint::from_be_slice_vartime(&n_buffer),
                BoxedUint::from_be_slice_vartime(&e_buffer),
            )
            .unwrap();
            Some(PublicKey::RsaV1_5Sha256(public_rsa_key.into()))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {

    use super::*;

    #[test]
    fn parse_ed25519_key_from_jwks() {
        let jwks: JwkSet = serde_json::from_str(
            r#"{
          "keys": [
            {
              "kty": "OKP",
              "crv": "Ed25519",
              "kid": "sender.example.org#key1",
              "x": "11qYAYKxCrfVS_7TyWQHOg7hcvPapiMlrwIaaPcHURo"
            }
          ]
        }"#,
        )
        .unwrap();

        assert!(try_public_key_from_jwk(&jwks.keys[0]).is_some())
    }
}
