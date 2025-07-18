use std::{env, process::exit};

use http::Uri;
use ocm_drivers::shares::InMemoryShareRepo;
use ocm_types::share::{NewShare, WebDavPermissions};
use opencloudmesh::common::HttpClient;
use opencloudmesh::discovery::discover;
use opencloudmesh::share::send_share;

#[tokio::main]
async fn main() {
    let args: Vec<String> = env::args().collect();

    let target = if let Some(target) = args.get(1) {
        Uri::try_from(target).expect("Invalid target!")
    } else {
        eprintln!("No recipient provided!");
        exit(1);
    };


    let new_share = NewShare {
        share_with: target.authority().expect("Invalid target!").to_string(),
        name: "Test Share".to_string(),
        description: None,
        provider_id: "test".to_string(),
        owner: format!("{}@test", env::var("USERNAME").unwrap()),
        sender: format!("{}@test", env::var("USERNAME").unwrap()),
        owner_display_name: Some(env::var("USERNAME").unwrap()),
        sender_display_name: Some(env::var("USERNAME").unwrap()),
        share_type: ocm_types::common::ShareType::User,
        resource_type: "file".to_string(),
        expiration: None,
        code: Some("asdf".to_string()),
        protocol: ocm_types::share::Protocol {
            name: "multi".to_string(),
            webdav: Some(ocm_types::share::WebDavProperties {
                uri: "example.org/".to_string(),
                shared_secret: Some("password".to_string()),
                permissions: vec![WebDavPermissions::Read],
                requirements: vec![],
            }),
            ..Default::default()
        },
    };

    let receiving_server = discover(&ReqwestClient, &target).await.expect("Discovery failed!");
    let share_response = send_share(&ReqwestClient, &InMemoryShareRepo::default(), &receiving_server, new_share).await;
    println!("{:#?}", share_response);
}

struct ReqwestClient;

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
        let client = reqwest::Client::new();
        client
            .post(url.to_string())
            .header("Content-Type", "application/json")
            .body(body.to_string())
            .send()
            .await
            .map_err(|e| e.to_string())?
            .error_for_status()
            .map_err(|e| e.to_string())?
            .text()
            .await
            .map_err(|e| e.to_string())
    }
}
