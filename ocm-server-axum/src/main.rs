use axum::{Router, error_handling::HandleErrorLayer};
use http::StatusCode;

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
use ocm_server_axum::http_client::ReqwestClient;
use ocm_types::common::ShareType;
use opencloudmesh::drivers::protocols::Protocol;
#[cfg(feature = "webdav")]
use std::env::home_dir;
#[cfg(feature = "htpasswd-users")]
use std::fs::File;
use std::{collections::HashMap, sync::Arc};

#[cfg(feature = "unix-users")]
use ocm_drivers::users::unix::UnixUserRepo;
use ocm_server_axum::{
    api::user_api, auth::HtpasswdLayer, discovery::discovery, notifications::notifications,
    shares::receiving_server,
};
#[cfg(not(any(feature = "unix-users", feature = "htpasswd-users")))]
use opencloudmesh::drivers::users::InMemoryUserRepo;
use opencloudmesh::drivers::{
    resources::ResourceRepo,
    shares::{InMemorySentShareRepo, InMemoryShareRepo},
};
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

    #[cfg(feature = "ogcapi")]
    // set rustls default crypto provider to avoid conflicts between request and axum_reverse_proxy
    let _ = rustls::crypto::ring::default_provider().install_default();
    #[cfg(feature = "ogcapi")]
    let resource_repo = OgcApi::new(
        // FIXME this shouldn't sign requests
        ReqwestClient::new("FIXME"),
        "https://demo.pygeoapi.io/stable/".parse().unwrap(),
    );

    #[cfg(feature = "webdav")]
    let sent_shares = InMemorySentShareRepo::<FsResource>::default();
    #[cfg(feature = "ogcapi")]
    let sent_shares = InMemorySentShareRepo::<CollectionResource>::default();
    let received_shares = InMemoryShareRepo::default();

    let supported_protocols: Arc<Vec<Box<dyn Protocol>>> = Arc::new(vec![
        #[cfg(feature = "ogcapi")]
        Box::new(OpenGeoMesh::new("/ogm".parse().unwrap())),
        #[cfg(feature = "webdav")]
        Box::new(Webdav::new("/dav".parse().unwrap())),
    ]);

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
        .merge(
            discovery(
                scheme,
                require_signature,
                provided_resources_and_protocols(&resource_repo, &supported_protocols),
            )
            .await,
        )
        .merge(receiving_server(
            ReqwestClient::new("FIXME"),
            received_shares.clone(),
            users.clone(),
            require_signature,
            supported_protocols.clone(),
            allow_http_fallback,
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
            sent_shares.clone(),
            received_shares.clone(),
            resource_repo.clone(),
            supported_protocols.clone(),
            allow_http_fallback,
            scheme,
        )
        .layer(htpasswd_layer.clone()),
    );

    #[cfg(feature = "webdav")]
    let app = app.nest_service("/dav/", WebdavProxy::new(sent_shares));
    #[cfg(feature = "ogcapi")]
    let app = app.nest_service("/ogm/", OpenGeoMeshProxy::new(sent_shares));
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

fn provided_resources_and_protocols(
    resource_repo: &impl ResourceRepo,
    supported_protocols: &Vec<Box<dyn Protocol>>,
) -> Vec<ocm_types::discovery::Resource> {
    resource_repo
        .resource_types()
        .iter()
        .map(|resource_type| {
            // FIXME filter for protocols supporting given resource
            let protocols = supported_protocols.iter().map(|protocol| {
                (
                    protocol.identifier().to_owned(),
                    protocol.endpoint().to_string(),
                )
            });

            ocm_types::discovery::Resource {
                name: resource_type.to_string(),
                share_types: vec![ShareType::User],
                protocols: HashMap::from_iter(protocols),
            }
        })
        .collect()
}

async fn handle_box_error(err: tower::BoxError) -> (StatusCode, String) {
    if err.is::<tower_allowed_hosts::error::Error>() {
        return (StatusCode::BAD_REQUEST, err.to_string());
    }
    (StatusCode::INTERNAL_SERVER_ERROR, "".to_string())
}
