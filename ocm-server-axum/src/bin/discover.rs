use std::{env, process::exit};

use http::Uri;
use opencloudmesh::common::HttpClient;
use opencloudmesh::discovery::discover;

#[tokio::main]
async fn main() {
    let args: Vec<String> = env::args().collect();

    let target = if let Some(target) = args.get(1) {
        target.try_into().expect("Invalid target!")
    } else {
        eprintln!("No target provided!");
        exit(1);
    };

    let discovery = discover(&ReqwestClient, &target).await;
    println!("{:#?}", discovery);
}

struct ReqwestClient;

impl HttpClient for ReqwestClient {
    async fn get(&self, url: &Uri) -> Result<String, String> {
        // FIXME errors
        reqwest::get(url.to_string())
            .await
            .map_err(|e| e.to_string())?
            .text()
            .await
            .map_err(|e| e.to_string())
    }

    async fn post(&self, url: &Uri, body: serde_json::Value) -> Result<String, String> {
        let client = reqwest::Client::new();
        client
            .post(url.to_string())
            .header("Content-Type", "application/json")
            .body(body.to_string())
            .send()
            .await
            .map_err(|e| e.to_string())?
            .text()
            .await
            .map_err(|e| e.to_string())
    }
}
