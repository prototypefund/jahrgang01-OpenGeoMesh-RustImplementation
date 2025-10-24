//! Protocols are used to exchange data between OCM Servers.
//! They are bound to a [ResourceType](crate::resources::Resource) which can be exchanged using
//! this protocol.

pub mod opengeomesh;
pub mod webdav;

pub use opencloudmesh::drivers::protocols::Protocol;
