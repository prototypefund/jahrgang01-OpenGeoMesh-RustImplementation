use http::{Request, Uri};
use opencloudmesh::common::HttpClient;
use tower::Service;

use crate::http_signatures::{get_or_create_secret_key, signer};

pub struct ReqwestClient;

impl HttpClient for ReqwestClient {
    async fn get(&self, url: &Uri) -> Result<String, String> {
        // FIXME errors
        reqwest::get(url.to_string())
            .await
            .map_err(|e| format!("{:?}", e))?
            .text()
            .await
            .map_err(|e| format!("{:?}", e))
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

        let key_id = "http://localhost:3000/.well-kown/ocm#signature";

        let request = signer(request, key_id, &secret_key).await;
        // dbg!(&request);
        let request2 = request
            .try_into()
            .expect("Failed to convert to reqwest request");
        dbg!(&request2);

        client
            .call(request2)
            .await
            .map_err(|e| e.to_string())?
            .error_for_status()
            .map_err(|e| e.to_string())?
            .text()
            .await
            .map_err(|e| e.to_string())
    }
}
