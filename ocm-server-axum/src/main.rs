use axum::{
    Json, Router, error_handling::HandleErrorLayer, routing::get,
};
use http::StatusCode;

#[cfg(feature = "htpasswd-users")]
use ocm_drivers::users::htpasswd::HtpasswdUserRepo;
#[cfg(feature = "htpasswd-users")]
use ocm_server_axum::auth;
#[cfg(feature = "htpasswd-users")]
use htpasswd_verify::Htpasswd;
#[cfg(feature = "htpasswd-users")]
use std::{fs::File, sync::Arc};
#[cfg(feature = "htpasswd-users")]
use axum::{Extension, response::IntoResponse, extract::State};
#[cfg(feature = "htpasswd-users")]
use opencloudmesh::drivers::{shares::ShareRepo, users::User};

#[cfg(feature = "unix-users")]
use ocm_drivers::users::unix::UnixUserRepo;
#[cfg(not(any(feature = "unix-users", feature = "htpasswd-users")))]
use opencloudmesh::drivers::users::InMemoryUserRepo;
use ocm_server_axum::{
    discovery::discovery, notifications::notifications, shares::receiving_server,
};
use opencloudmesh::drivers::shares::InMemoryShareRepo;
use serde_json::json;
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
    let (users, htpasswd_verify) = {
        // TODO path to htpasswd file should be taken from config?
        let data = std::fs::read_to_string(htpasswd_path).expect("Can't read htpasswd file");
        let mut user_file = File::open(htpasswd_path).expect("htpasswd file not found");
        (
            HtpasswdUserRepo::new(&mut user_file),
            Arc::new(Htpasswd::new_owned(&data)),
        )
    };

    let sent_shares = InMemoryShareRepo::default();
    let received_shares = InMemoryShareRepo::default();

    // TODO this should be taken from some config
    let trusted_fqdns = vec![
        "caddy".to_string(),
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
    // TODO this should be taken from some config
    let require_signature = true;

    let app = Router::new()
        .merge(discovery(scheme, require_signature).await)
        .merge(receiving_server(
            received_shares.clone(),
            users.clone(),
            require_signature,
        ))
        .merge(notifications(sent_shares, received_shares.clone()))
        // TODO this is necessary to support http with nextcloud??
        .nest(
            "/ocs/v2.php/cloud",
            receiving_server(received_shares.clone(), users, require_signature),
        )
        .route(
            "/status.php",
            get(|| async {
                Json(json!({
                    "installed":true,
                    "maintenance":false,
                    "needsDbUpgrade":false,
                    "version":"31.0.6.2",
                    "versionstring":"31.0.6",
                    "edition":"",
                    "productname":"Nextcloud",
                    "extendedSupport":false
                }))
            }),
        )
        .layer(layer);

    #[cfg(feature = "htpasswd-users")]
    let app = app.route(
        "/sharing/received-shares",
        get(list_received_shares::<InMemoryShareRepo>)
            .with_state(received_shares.clone())
            .layer(axum::middleware::from_fn_with_state(
                htpasswd_verify,
                auth::htpasswd_basic_auth,
            )),
    );

    #[cfg(feature = "tracing")]
    let app = app.layer(tower_http::trace::TraceLayer::new_for_http());

    let listener = tokio::net::TcpListener::bind("0.0.0.0:3000").await.unwrap();
    axum::serve(listener, app).await.unwrap();
}

#[cfg(feature = "htpasswd-users")]
async fn list_received_shares<T: ShareRepo>(
    State(received_shares): State<T>,
    Extension(user): Extension<User>,
) -> impl IntoResponse {
    dbg!(user);
    match received_shares
        .get_by_recipient("matthias@localhost:3000")
        .await
    {
        Ok(shares) => (http::StatusCode::OK, Json(json!({"shares": shares}))),
        Err(e) => (e.status_code(), Json(json!(e))),
    }
}

async fn handle_box_error(err: tower::BoxError) -> (StatusCode, String) {
    if err.is::<tower_allowed_hosts::error::Error>() {
        return (StatusCode::BAD_REQUEST, err.to_string());
    }
    (StatusCode::INTERNAL_SERVER_ERROR, "".to_string())
}
