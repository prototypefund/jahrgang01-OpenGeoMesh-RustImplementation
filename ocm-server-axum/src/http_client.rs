use http::{Request, Uri};
use opencloudmesh::common::HttpClient;
use tower::Service;

use crate::http_signatures::{key_provider::get_or_create_secret_key, with_http_signature};

#[derive(Debug, Clone)]
pub struct ReqwestClient{
    key_id: String,
}

impl ReqwestClient {
    pub fn new(key_id: impl Into<String>) -> Self {
        Self{
            key_id: key_id.into()
        }
    }
}

impl HttpClient for ReqwestClient {
    async fn get(&self, url: &Uri) -> Result<String, String> {
        // FIXME errors
        reqwest::get(url.to_string())
            .await
            .map_err(|e| format!("{e:?}"))?
            .text()
            .await
            .map_err(|e| format!("{e:?}"))
    }

    async fn post(&self, url: &Uri, body: serde_json::Value) -> Result<String, String> {
        let mut client = reqwest::Client::new();
        let request = Request::builder()
            .method("POST")
            .uri(url)
            .header("Content-Type", "application/json")
            .body(reqwest::Body::from(body.to_string()))
            .map_err(|e| e.to_string())?;

        let secret_key = get_or_create_secret_key()
            .await
            .map_err(|e| e.to_string())?;

        // #[cfg(not(feature = "nextcloud-hacks"))]
        // let request = with_http_signature(request, &self.key_id, &secret_key).await;
        let request2 = request
            .try_into()
            .expect("Failed to convert to reqwest request");

        let response = client.call(request2).await.map_err(|e| e.to_string())?;

        if let Err(e) = response.error_for_status_ref() {
            let err_text = response.text().await.map_err(|e| e.to_string()).unwrap_or("(Failed to read body of Http Response Error)".to_string());
            Err(format!("{e}: {err_text}"))?
        } else {
            response.text().await.map_err(|e| e.to_string())
        }
    }
}
