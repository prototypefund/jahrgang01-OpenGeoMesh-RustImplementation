// SPDX-FileCopyrightText: 2026 Matthias Kraus <info@opengeomesh.org>
//
// SPDX-License-Identifier: LGPL-3.0-or-later

use std::env::home_dir;
use std::{env, process::exit};

use http::Uri;
use ocm_drivers::resources::fs::{Fs, FsResource};
use ocm_server_axum::http_client::ReqwestClient;
use ocm_types::common::OcmAddress;
use ocm_types::share::{AccessType, WebDavPermissions};
use opencloudmesh::discovery::discover;
use opencloudmesh::drivers::protocols::MultiProtocol;
use opencloudmesh::drivers::resources::{Resource, ResourceRepo};
use opencloudmesh::share::send_share;

#[tokio::main]
async fn main() {
    let args: Vec<String> = env::args().collect();

    let target = if let Some(target) = args.get(1) {
        OcmAddress::try_from(target.as_str()).expect("Invalid target!")
    } else {
        eprintln!("No recipient provided!");
        exit(1);
    };

    let resource_repo = Fs::new(home_dir().unwrap());

    let resource = if let Some(resource) = args.get(2) {
        resource_repo
            .get_resource(resource)
            .await
            .expect("Invalid resource!")
    } else {
        eprintln!("No resource provided!");
        exit(1);
    };

    let sender: OcmAddress = format!("{}@localhost:3000", env::var("USERNAME").unwrap())
        .try_into()
        .expect("Invalid OCM Address");

    let protocol = MultiProtocol {
        webdav: Some(dummy_resource_to_webdav(&resource)),
        ..Default::default()
    };

    let client = ReqwestClient::new(None, true).await;
    let receiving_server = discover(
        &client,
        &Uri::try_from(target.get_server_url()).unwrap(),
    )
    .await
    .expect("Discovery failed!");
    let share_response = send_share(
        &client,
        "test".to_string(),
        sender,
        &receiving_server,
        target,
        &resource,
        protocol,
    )
    .await;
    println!("{share_response:#?}");
}

fn dummy_resource_to_webdav(resource: &FsResource) -> ocm_types::share::WebDavProperties {
    ocm_types::share::WebDavProperties {
        access_types: vec![AccessType::Remote],
        uri: format!("https://fqdn/some-webdav/{}", resource.uri()),
        shared_secret: Some("password".to_string()),
        refresh_token: None,
        permissions: vec![WebDavPermissions::Read],
        requirements: vec![],
    }
}
