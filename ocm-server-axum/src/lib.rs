pub mod discovery;
pub mod shares;
pub mod notifications;

//FIXME this should probably be pub(crate) only
pub mod http_signatures;
pub mod http_client;

#[cfg(feature = "htpasswd-users")]
pub mod auth;
