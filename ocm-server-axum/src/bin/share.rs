use std::env::home_dir;
use std::{env, process::exit};

use http::Uri;
use ocm_drivers::resources::fs::{Fs, FsResource};
use ocm_server_axum::http_client::ReqwestClient;
use ocm_types::common::OcmAddress;
use ocm_types::share::{NewShare, WebDavPermissions};
use opencloudmesh::discovery::discover;
use opencloudmesh::drivers::shares::InMemorySentShareRepo;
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
    let new_share = NewShare {
        share_with: target.clone(),
        name: resource.name().to_string(),
        description: None,
        provider_id: "test".to_string(),
        owner: sender.clone(),
        sender,
        owner_display_name: Some(env::var("USERNAME").unwrap()),
        sender_display_name: Some(env::var("USERNAME").unwrap()),
        share_type: ocm_types::common::ShareType::User,
        resource_type: "file".to_string(),
        expiration: None,
        code: Some("asdf".to_string()),
        protocol: ocm_types::share::Protocol {
            name: "multi".to_string(),
            webdav: Some(dummy_resource_to_webdav(&resource)),
            ..Default::default()
        },
    };

    let receiving_server = discover(
        &ReqwestClient,
        &Uri::try_from(target.get_server_url()).unwrap(),
        true,
    )
    .await
    .expect("Discovery failed!");
    let share_response = send_share(
        &ReqwestClient,
        &InMemorySentShareRepo::<FsResource>::new(),
        &receiving_server,
        new_share,
        resource
    )
    .await;
    println!("{share_response:#?}");
}

fn dummy_resource_to_webdav(resource: &FsResource) -> ocm_types::share::WebDavProperties {
    ocm_types::share::WebDavProperties {
        uri: format!("https://fqdn/some-webdav/{}", resource.uri()),
        shared_secret: Some("password".to_string()),
        permissions: vec![WebDavPermissions::Read],
        requirements: vec![],
    }
}
