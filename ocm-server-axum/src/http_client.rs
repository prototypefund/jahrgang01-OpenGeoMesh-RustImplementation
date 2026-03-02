// SPDX-FileCopyrightText: 2026 Matthias Kraus <info@opengeomesh.org>
//
// SPDX-License-Identifier: LGPL-3.0-or-later

use http::{Request, Uri};
use httpsig_hyper::prelude::SecretKey;
use opencloudmesh::common::HttpClient;
use reqwest::Client;

use crate::http_signatures::{key_provider::get_or_create_secret_key, with_http_signature};

#[derive(Debug, Clone)]
pub struct ReqwestClient {
    key_id: Option<String>,
    secret_key: Option<SecretKey>,
    client: Client,
    allow_http: bool,
}

impl ReqwestClient {
    pub async fn new(key_id: Option<String>, allow_http: bool) -> Self {
        let client = Client::builder().https_only(!allow_http).build().unwrap();

        let secret_key = if key_id.is_some() {
            let signing_key = get_or_create_secret_key()
                .await
                .expect("Failed to get or create a secret while http signatures are enabled!");
            // signing_key.to_bytes()
            Some(SecretKey::from_bytes(
                &httpsig_hyper::prelude::AlgorithmName::Ed25519,
                signing_key.as_bytes(),
            ).unwrap())
        } else {
            None
        };

        Self {
            key_id,
            secret_key,
            client,
            allow_http,
        }
    }
}

impl HttpClient for ReqwestClient {
    async fn get(&self, url: &Uri) -> Result<String, String> {
        // FIXME errors
        self.client
            .get(url.to_string())
            .header("Accept", "application/json")
            .send()
            .await
            .map_err(|e| format!("{e:?}"))?
            .text()
            .await
            .map_err(|e| format!("{e:?}"))
    }

    async fn post(&self, url: &Uri, body: serde_json::Value) -> Result<String, String> {
        let request = Request::builder()
            .method("POST")
            .uri(url)
            .header("Content-Type", "application/json")
            .body(reqwest::Body::from(body.to_string()))
            .map_err(|e| e.to_string())?;

        #[cfg(not(feature = "nextcloud-hacks"))]
        let request = if let Some(ref key_id) = self.key_id {
            with_http_signature(
                request,
                key_id,
                self.secret_key
                    .as_ref()
                    .expect("This should only be None when key_id is None"),
            )
            .await
        } else {
            request
        };

        let request2 = request
            .try_into()
            .expect("Failed to convert to reqwest request");

        let response = self
            .client
            .execute(request2)
            .await
            .map_err(|e| e.to_string())?;

        if let Err(e) = response.error_for_status_ref() {
            let err_text = response
                .text()
                .await
                .map_err(|e| e.to_string())
                .unwrap_or("(Failed to read body of Http Response Error)".to_string());
            Err(format!("{e}: {err_text}"))?
        } else {
            response.text().await.map_err(|e| e.to_string())
        }
    }

    fn allow_http(&self) -> bool {
        self.allow_http
    }
}
