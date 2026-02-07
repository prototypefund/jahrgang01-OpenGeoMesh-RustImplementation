// SPDX-FileCopyrightText: 2026 Matthias Kraus <info@opengeomesh.org>
//
// SPDX-License-Identifier: LGPL-3.0-or-later

use std::{env, process::exit};

use ocm_server_axum::http_client::ReqwestClient;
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

    let discovery = discover(&ReqwestClient::new(None, true).await, &target).await;
    println!("{discovery:#?}");
}
