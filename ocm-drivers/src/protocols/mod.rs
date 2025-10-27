//! Protocols are used to exchange data between OCM Servers.
//! They are bound to a [ResourceType](crate::resources::Resource) which can be exchanged using
//! this protocol.

pub mod opengeomesh;
pub mod webdav;

use ocm_types::discovery::Discovery;
pub use opencloudmesh::drivers::protocols::Protocol;
use opencloudmesh::drivers::protocols::ProtocolError;

trait ProtocolExt: Protocol {
    fn resolve_protocol_endpoint(
        &self,
        sending_server: &Discovery,
    ) -> Result<String, ProtocolError> {
        let protocol_endpoint = sending_server
        .resource_types
        .iter()
        .find_map(|resource_type| {
            if self.supported_resource_types().contains(&resource_type.name.as_str()) {
                resource_type
                    .protocols
                    .iter()
                    .find_map(|(protocol, protocol_endpoint)| {
                        if protocol == self.identifier() {
                            Some(protocol_endpoint.to_string())
                        } else {
                            None
                        }
                    })
            } else {
                None
            }
        }).ok_or(
                ProtocolError::InvalidProtocolProperties(
                    "Sending Server does not provide an endpoint for opengeomesh protocol to use with relative share uri.".to_string()
                )
        )?;
        Ok(protocol_endpoint)
    }
}
