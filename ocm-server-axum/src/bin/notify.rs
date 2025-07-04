use std::{env, process::exit};

use http::Uri;
use ocm_types::notification::NewNotification;
use opencloudmesh::common::HttpClient;
use opencloudmesh::notifications::send_notification;
use serde_json::json;

#[tokio::main]
async fn main() {
    let args: Vec<String> = env::args().collect();

    let target = if let Some(target) = args.get(1) {
        target.try_into().expect("Invalid target!")
    } else {
        eprintln!("No recipient provided!");
        exit(1);
    };

    let notification_type = if let Some(notification_type) = args.get(2) {
        notification_type
    } else {
        eprintln!("No notification type provided!");
        exit(1);
    };

    let notification = NewNotification {
        notification_type: notification_type.to_string(),
        resource_type: "file".to_string(),
        provider_id: "test".to_string(),
        // Nextcloud requires sharedSecret in notification for authorization!
        notification: Some(json!({"sharedSecret":"password"})),
    };

    let notification_response = send_notification(&ReqwestClient, &target, notification).await;
    println!("{:#?}", notification_response);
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
            // .error_for_status()
            // .map_err(|e| e.to_string())?
            .text()
            .await
            .map_err(|e| e.to_string())
    }
}
