// SPDX-FileCopyrightText: 2026 Matthias Kraus <info@opengeomesh.org>
//
// SPDX-License-Identifier: LGPL-3.0-or-later

use axum::error_handling::HandleErrorLayer;
use envconfig::Envconfig;
use http::{StatusCode, Uri};

use ocm_drivers::shares::monitor::ReceivedShareRepoMonitor;
#[cfg(feature = "htpasswd-users")]
use ocm_drivers::users::htpasswd::HtpasswdUserRepo;
#[cfg(feature = "ogcapi")]
use ocm_drivers::{
    protocols::opengeomesh::{OpenGeoMesh, OpenGeoMeshProxy},
    resources::ogcapi::{CollectionResource, OgcApi},
};
#[cfg(feature = "webdav")]
use ocm_drivers::{
    protocols::webdav::Webdav, protocols::webdav::WebdavProxy, resources::fs::Fs,
    resources::fs::FsResource,
};
use ocm_server_axum::{http_client::ReqwestClient, setup_ocm_router};
use opencloudmesh::drivers::protocols::Protocol;
use tokio::signal;
#[cfg(feature = "webdav")]
use std::env::home_dir;
#[cfg(feature = "htpasswd-users")]
use std::fs::File;
use std::sync::Arc;
use tower_http::cors::CorsLayer;

#[cfg(feature = "unix-users")]
use ocm_drivers::users::unix::UnixUserRepo;
use ocm_server_axum::{api::user_api, auth::HtpasswdLayer};
use opencloudmesh::drivers::shares::{InMemorySentShareRepo, InMemoryShareRepo};
#[cfg(not(any(feature = "unix-users", feature = "htpasswd-users")))]
use opencloudmesh::drivers::users::InMemoryUserRepo;
use tower::ServiceBuilder;
use tower_allowed_hosts::AllowedHostLayer;
#[cfg(feature = "tracing")]
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};

#[derive(Envconfig, Clone, Debug)]
struct Config {
    /// URL to use to access this OCM Server. This should only be set to http in testing setups
    #[envconfig(from = "OCM_SERVER_URL", default = "https://localhost:3000")]
    ocm_server_url: String,
    #[envconfig(from = "OCM_ALLOW_HTTP", default = "false")]
    allow_http_fallback: bool,
    /// Signatures are not yet compatible with Nextcloud
    #[envconfig(from = "OCM_REQUIRE_SIGNATURES", default = "true")]
    require_signature: bool,

    #[cfg(feature = "ogcapi")]
    #[envconfig(from = "OGM_OGCAPI_RESOURCE_URI")]
    ogcapi_resource_uri: Uri
}

static CONFIG: std::sync::LazyLock<Config> = std::sync::LazyLock::new(|| Config::init_from_env().unwrap());

#[tokio::main]
async fn main() {
    #[cfg(feature = "tracing")]
    tracing_subscriber::registry()
        .with(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| {
                // axum logs rejections from built-in extractors with the `axum::rejection`
                // target, at `TRACE` level. `axum::rejection=trace` enables showing those events
                format!(
                    "{}=debug,tower_http=debug,axum::rejection=trace",
                    env!("CARGO_CRATE_NAME")
                )
                .into()
            }),
        )
        .with(tracing_subscriber::fmt::layer())
        .init();

    #[cfg(not(feature = "nextcloud-hacks"))]
    let key_id = Some(format!(
        "{}/.well-known/ocm#signature", CONFIG.ocm_server_url
    ));
    #[cfg(feature = "nextcloud-hacks")]
    let key_id = None;

    let client = ReqwestClient::new(key_id, CONFIG.allow_http_fallback).await;

    #[cfg(not(any(feature = "unix-users", feature = "htpasswd-users")))]
    let users = InMemoryUserRepo::default();
    #[cfg(feature = "unix-users")]
    let users = UnixUserRepo::default();

    #[cfg(feature = "htpasswd-users")]
    let htpasswd_path = "htpasswd";
    #[cfg(feature = "htpasswd-users")]
    let users = {
        // TODO path to htpasswd file should be taken from config?
        let mut user_file = File::open(htpasswd_path).expect("htpasswd file not found");
        HtpasswdUserRepo::new(&mut user_file)
    };

    #[cfg(feature = "webdav")]
    let resource_repo = Fs::new(home_dir().unwrap());

    #[cfg(feature = "ogcapi")]
    // set rustls default crypto provider to avoid conflicts between request and axum_reverse_proxy
    let _ = rustls::crypto::ring::default_provider().install_default();
    #[cfg(feature = "ogcapi")]
    let resource_repo = OgcApi::new(
        ReqwestClient::new(None, true).await,
        CONFIG.ogcapi_resource_uri.clone()
    );

    #[cfg(feature = "webdav")]
    let sent_shares = InMemorySentShareRepo::<FsResource>::default();
    #[cfg(feature = "ogcapi")]
    let sent_shares = InMemorySentShareRepo::<CollectionResource>::default();
    let received_shares = ReceivedShareRepoMonitor::new(InMemoryShareRepo::default());

    let supported_protocols: Arc<Vec<Box<dyn Protocol>>> = Arc::new(vec![
        #[cfg(feature = "ogcapi")]
        Box::new(OpenGeoMesh::new("/ogm".parse().unwrap())),
        #[cfg(feature = "webdav")]
        Box::new(Webdav::new("/dav".parse().unwrap())),
    ]);

    // TODO this should be taken from some config
    let (scheme, fqdn) = CONFIG.ocm_server_url.split_once("://").expect("OCM_SERVER_URL must contain a scheme, e.g. https://...");
    let trusted_fqdns = vec![
        fqdn.to_string()
    ];

    let handle_error_layer = HandleErrorLayer::new(handle_box_error);
    let allowed_hosts_layer: AllowedHostLayer<String, String> =
        tower_allowed_hosts::AllowedHostLayer::default().extend_hosts(trusted_fqdns);
    let layer = ServiceBuilder::new()
        .layer(handle_error_layer)
        .layer(allowed_hosts_layer);

    let cors_layer = CorsLayer::very_permissive();

    let app = setup_ocm_router(
        client.clone(),
        received_shares.clone(),
        sent_shares.clone(),
        users.clone(),
        resource_repo.clone(),
        CONFIG.require_signature,
        scheme,
        supported_protocols.clone(),
    )
    .await;

    #[cfg(feature = "htpasswd-users")]
    let htpasswd_layer = HtpasswdLayer::new(htpasswd_path);
    #[cfg(feature = "htpasswd-users")]
    let app = app.nest(
        "/api/",
        user_api(
            sent_shares.clone(),
            received_shares.clone(),
            resource_repo.clone(),
            supported_protocols.clone(),
            scheme,
            client.clone(),
        )
        .layer(htpasswd_layer.clone())
        .layer(cors_layer.clone()),
    );

    #[cfg(feature = "webdav")]
    let app = app.nest_service("/dav/", WebdavProxy::new(sent_shares));
    #[cfg(feature = "ogcapi")]
    let app = app.nest_service("/ogm/", OpenGeoMeshProxy::new(sent_shares));
    #[cfg(all(feature = "ogcapi", feature = "htpasswd-users"))]
    let app = app.nest_service(
        "/api/ogc/",
        ocm_server_axum::api::ogcapi(received_shares, client.clone())
            .layer(htpasswd_layer)
            .layer(cors_layer),
    );

    let app = app.layer(layer);

    #[cfg(feature = "tracing")]
    let app = app.layer(tower_http::trace::TraceLayer::new_for_http());

    // FIXME PORT should be taken from OCM_SERVER_URL ?
    let listener = tokio::net::TcpListener::bind("0.0.0.0:3000").await.unwrap();
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await.unwrap();
}

async fn shutdown_signal() {
    let ctrl_c = async {
        signal::ctrl_c()
            .await
            .expect("failed to install Ctrl+C handler");
    };

    #[cfg(unix)]
    let terminate = async {
        signal::unix::signal(signal::unix::SignalKind::terminate())
            .expect("failed to install signal handler")
            .recv()
            .await;
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }

    #[cfg(feature = "tracing")]
    tracing::info!("Stopping")
}

async fn handle_box_error(err: tower::BoxError) -> (StatusCode, String) {
    if err.is::<tower_allowed_hosts::error::Error>() {
        return (StatusCode::BAD_REQUEST, err.to_string());
    }
    (StatusCode::INTERNAL_SERVER_ERROR, "".to_string())
}
