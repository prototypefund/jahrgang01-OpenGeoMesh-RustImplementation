use std::{env, process::exit};

use ocm_server_axum::http_client::ReqwestClient;
use ocm_types::notification::NewNotification;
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

