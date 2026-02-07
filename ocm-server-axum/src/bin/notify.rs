// SPDX-FileCopyrightText: 2026 Matthias Kraus <info@opengeomesh.org>
//
// SPDX-License-Identifier: LGPL-3.0-or-later

use std::{env, process::exit};

use http::Uri;
use ocm_server_axum::http_client::ReqwestClient;
use ocm_types::notification::NewNotification;
use opencloudmesh::{discovery::discover, notifications::send_notification};
use serde_json::json;

#[tokio::main]
async fn main() {
    let args: Vec<String> = env::args().collect();

    let client = ReqwestClient::new(None, true).await;
    let target = if let Some(target) = args.get(1) {
        discover(&client, &Uri::try_from(target).expect("Invalid target!"))
            .await
            .expect("Discovery failed!")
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

    let notification_response = send_notification(&client, &target, notification).await;
    println!("{notification_response:#?}");
}

