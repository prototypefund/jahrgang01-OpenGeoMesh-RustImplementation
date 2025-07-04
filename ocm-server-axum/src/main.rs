use axum::Router;
#[cfg(feature = "unix-users")]
use ocm_drivers::unix_users::UnixUserRepo;
#[cfg(not(feature = "unix-users"))]
use ocm_drivers::users::InMemoryUserRepo;
use ocm_drivers::shares::InMemoryShareRepo;
use ocm_server_axum::{discovery::discovery, notifications::notifications, shares::receiving_server};

#[tokio::main]
async fn main() {
    #[cfg(not(feature = "unix-users"))]
    let users = InMemoryUserRepo::default();
    #[cfg(feature = "unix-users")]
    let users = UnixUserRepo::default();

    let sent_shares = InMemoryShareRepo::default();
    let received_shares = InMemoryShareRepo::default();
    let fqdn = "localhost:3000";
    let app = 
    Router::new()
        .merge(discovery(fqdn))
        .merge(receiving_server(received_shares.clone(), users, fqdn))
        .merge(notifications(sent_shares, received_shares));

    let listener = tokio::net::TcpListener::bind("0.0.0.0:3000").await.unwrap();
    axum::serve(listener, app).await.unwrap();
}

