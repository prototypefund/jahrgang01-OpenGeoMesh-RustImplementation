use std::{env, process::exit};

use opencloudmesh::discovery::{HttpClient, discover};


#[tokio::main]
async fn main() {
    let args: Vec<String> = env::args().collect();

    let target = if let Some(target) = args.get(1) {
        target
    } else {
        eprintln!("No target provided!");
        exit(1);
    };

    let discovery = discover(
        ReqwestClient,
        target
    )
    .await;
    println!("{:#?}", discovery);
}

struct ReqwestClient;

impl HttpClient for ReqwestClient {
    async fn get(&self, url: String) -> Result<String, String> {
        // FIXME errors
        reqwest::get(url)
            .await
            .map_err(|e| e.to_string())?
            .text()
            .await
            .map_err(|e| e.to_string())
    }
}
