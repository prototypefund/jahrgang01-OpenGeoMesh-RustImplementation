/// Send and receive shares.
pub mod share;
/// Provide and discover capabilities of OCM Servers.
pub mod discovery;
/// Notify OCM Servers on changes to shares or users.
pub mod notifications;

/// traits to provide the protocol implementation with a generic.
/// HTTP client
pub mod common;
/// This crate does not provide backend implementations to store
/// users and shares. Instead traits with the necessary functionality 
/// are used.
///
/// Implement these traits yourself for integration into your application.
/// See [ocm-drivers](https://docs.rs/ocm-drivers/latest) for examples.
pub mod drivers;

