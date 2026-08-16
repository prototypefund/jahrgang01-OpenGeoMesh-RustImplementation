// SPDX-FileCopyrightText: 2026 Matthias Kraus <info@opengeomesh.org>
//
// SPDX-License-Identifier: LGPL-3.0-or-later

use std::collections::HashSet;
use std::env::home_dir;
use std::{env, process::exit};

use http::Uri;
use ocm_drivers::protocols::Protocol;
use ocm_drivers::protocols::webdav::Webdav;
use ocm_drivers::resources::fs::Fs;
use ocm_server_axum::http_client::ReqwestClient;
use ocm_types::common::OcmAddress;
use opencloudmesh::discovery::discover;
use opencloudmesh::drivers::protocols::Permission;
use opencloudmesh::drivers::resources::ResourceRepo;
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

    let client = ReqwestClient::new(None, true).await;
    let supported_protocols: Vec<Box<dyn Protocol>> =
        vec![Box::new(Webdav::new("/dav".parse().unwrap()))];
    let receiving_server = discover(&client, &Uri::try_from(target.get_server_url()).unwrap())
        .await
        .expect("Discovery failed!");
    let share_response = send_share(
        &client,
        "test".to_string(),
        sender,
        &receiving_server,
        target,
        &resource,
        &HashSet::from([Permission::Read]),
        supported_protocols.as_slice(),
    )
    .await;
    println!("{share_response:#?}");
}
