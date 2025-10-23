use axum::{Router, error_handling::HandleErrorLayer};
use http::StatusCode;

use ocm_drivers::{protocols::Protocol, resources::ogcapi::CollectionResource};
#[cfg(feature = "ogcapi")]
use ocm_drivers::protocols::opengeomesh::OpenGeoMesh;
#[cfg(feature = "webdav")]
use ocm_drivers::protocols::webdav::Webdav;
#[cfg(feature = "webdav")]
use ocm_drivers::resources::fs::Fs;
#[cfg(feature = "ogcapi")]
use ocm_drivers::resources::ogcapi::OgcApi;
#[cfg(feature = "htpasswd-users")]
use ocm_drivers::users::htpasswd::HtpasswdUserRepo;
#[cfg(feature = "ogcapi")]
use ocm_server_axum::http_client::ReqwestClient;
#[cfg(feature = "webdav")]
use std::env::home_dir;
#[cfg(feature = "htpasswd-users")]
use std::fs::File;

#[cfg(feature = "unix-users")]
use ocm_drivers::users::unix::UnixUserRepo;
use ocm_server_axum::{
    api::user_api, auth::HtpasswdLayer, discovery::discovery, notifications::notifications,
    shares::receiving_server,
};
use opencloudmesh::drivers::shares::{InMemorySentShareRepo, InMemoryShareRepo};
#[cfg(not(any(feature = "unix-users", feature = "htpasswd-users")))]
use opencloudmesh::drivers::users::InMemoryUserRepo;
use tower::ServiceBuilder;
use tower_allowed_hosts::AllowedHostLayer;
#[cfg(feature = "tracing")]
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};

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
    #[cfg(feature = "webdav")]
    let protocol = Webdav::new("/dav".parse().unwrap());

    #[cfg(feature = "ogcapi")]
    // set rustls default crypto provider to avoid conflicts between request and axum_reverse_proxy
    let _ = rustls::crypto::ring::default_provider().install_default();
    #[cfg(feature = "ogcapi")]
    let resource_repo = OgcApi::new(
        // FIXME this shouldn't sign requests
        ReqwestClient::new("FIXME"),
        "https://demo.pygeoapi.io/stable/".parse().unwrap(),
    );

    #[cfg(feature = "ogcapi")]
    let sent_shares = InMemorySentShareRepo::<CollectionResource>::default();
    let received_shares = InMemoryShareRepo::default();

    #[cfg(feature = "ogcapi")]
    let protocol = OpenGeoMesh::new("/ogm".parse().unwrap(), sent_shares.clone());

    // TODO this should be taken from some config
    let trusted_fqdns = vec![
        "caddy".to_string(),
        "localhost".to_string(),
        "localhost:3000".to_string(),
        "127.0.0.1:3000".to_string(),
    ];

    let handle_error_layer = HandleErrorLayer::new(handle_box_error);
    let allowed_hosts_layer: AllowedHostLayer<String, String> =
        tower_allowed_hosts::AllowedHostLayer::default().extend_hosts(trusted_fqdns);
    let layer = ServiceBuilder::new()
        .layer(handle_error_layer)
        .layer(allowed_hosts_layer);

    // TODO this should be set in config and default to https
    let scheme = "http";
    // if http may be used in discovery. Should only be allowed for testing!
    let allow_http_fallback = true;
    // TODO this should be taken from some config
    // This needs to be false for nextcloud
    let require_signature = false;

    let app = Router::new()
        .merge(discovery(scheme, require_signature, vec![protocol.resource_type()]).await)
        .merge(receiving_server(
            received_shares.clone(),
            users.clone(),
            require_signature,
        ))
        .merge(notifications(
            sent_shares.clone(),
            received_shares.clone(),
            require_signature,
        ));

    #[cfg(feature = "htpasswd-users")]
    let htpasswd_layer = HtpasswdLayer::new(htpasswd_path);
    #[cfg(feature = "htpasswd-users")]
    let app = app.nest(
        "/sharing/",
        user_api(
            sent_shares,
            received_shares.clone(),
            resource_repo,
            protocol.clone(),
            allow_http_fallback,
            scheme,
        )
        .layer(htpasswd_layer.clone()),
    );

    #[cfg(feature = "webdav")]
    let app = app.nest_service("/dav/", protocol);
    #[cfg(feature = "ogcapi")]
    let app = app.nest_service("/ogm/", protocol);
    #[cfg(all(feature = "ogcapi", feature = "htpasswd-users"))]
    let app = app.nest_service(
        "/sharing/ogc/",
        ocm_server_axum::api::ogcapi(received_shares).layer(htpasswd_layer),
    );

    let app = app.layer(layer);

    #[cfg(feature = "tracing")]
    let app = app.layer(tower_http::trace::TraceLayer::new_for_http());

    let listener = tokio::net::TcpListener::bind("0.0.0.0:3000").await.unwrap();
    axum::serve(listener, app).await.unwrap();
}

async fn handle_box_error(err: tower::BoxError) -> (StatusCode, String) {
    if err.is::<tower_allowed_hosts::error::Error>() {
        return (StatusCode::BAD_REQUEST, err.to_string());
    }
    (StatusCode::INTERNAL_SERVER_ERROR, "".to_string())
}
