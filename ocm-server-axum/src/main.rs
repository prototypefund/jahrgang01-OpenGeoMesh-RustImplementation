use axum::{routing::get, Json, Router};
use http::{HeaderName, HeaderValue, header::CONTENT_TYPE};
use ocm_drivers::shares::InMemoryShareRepo;
#[cfg(feature = "unix-users")]
use ocm_drivers::unix_users::UnixUserRepo;
#[cfg(not(feature = "unix-users"))]
use ocm_drivers::users::InMemoryUserRepo;
use ocm_server_axum::{
    discovery::discovery, notifications::notifications, shares::receiving_server,
};
use serde_json::json;
use tower::ServiceBuilder;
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

    #[cfg(not(feature = "unix-users"))]
    let users = InMemoryUserRepo::default();
    #[cfg(feature = "unix-users")]
    let users = UnixUserRepo::default();

    let sent_shares = InMemoryShareRepo::default();
    let received_shares = InMemoryShareRepo::default();
    // let fqdn = "localhost:3000";
    let fqdn = "caddy";
    let app = Router::new()
        .merge(discovery(fqdn))
        .merge(receiving_server(
            received_shares.clone(),
            users.clone(),
            fqdn,
        ))
        .merge(notifications(sent_shares, received_shares.clone()))
        // TODO this is necessary to support http with nextcloud??
        .nest(
            "/ocs/v2.php/cloud",
            receiving_server(received_shares.clone(), users, fqdn),
        ).route("/status.php", get(|| async {Json(json!({
            "installed":true,
            "maintenance":false,
            "needsDbUpgrade":false,
            "version":"31.0.6.2",
            "versionstring":"31.0.6",
            "edition":"",
            "productname":"Nextcloud",
            "extendedSupport":false
        }))}));
    // .layer(
    //     // default Content-Type to application/json if missing (e.g. from Nextcloud)
    //     ServiceBuilder::new().map_request(|mut req: http::Request<axum::body::Body>| {
    //         // if !req.headers().contains_key(CONTENT_TYPE) {
    //             req.headers_mut().insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    //         // };
    //         req
    //     }),
    // );
    #[cfg(feature = "tracing")]
    let app = app.layer(tower_http::trace::TraceLayer::new_for_http());

    let listener = tokio::net::TcpListener::bind("0.0.0.0:3000").await.unwrap();
    axum::serve(listener, app).await.unwrap();
}
