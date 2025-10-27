use std::collections::HashMap;

use http::Uri;
use ocm_types::{
    discovery::Discovery,
    error::{Error, ValidationError},
    share::{DataTxProperties, NewShare, WebAppProperties, WebDavProperties},
};
use serde_json::Value;

use super::shares::ProviderId;

pub trait Protocol: Send + Sync + 'static {
    fn new(endpoint: Uri) -> Self
    where
        Self: Sized;

    /// Share a resource using this [Protocol]. 
    ///
    /// Returns the necessary metadata to access the shared resource and a hash of the 
    /// shared key.
    fn share_resource(
        &self,
        provider_id: &ProviderId,
    ) -> Result<MultiProtocolProperties, &'static str>;

    fn endpoint(&self) -> &Uri;

    fn identifier(&self) -> &'static str;

    fn supported_resource_types(&self) -> &[&str];

    fn resolve_client_properties(
        &self,
        sending_server: &Discovery,
        new_share: &NewShare,
    ) -> Result<MultiProtocolProperties, ProtocolError>;
}

// unifies legacy protocol formats. Should always store resolved absolute protocol endpoints.
#[derive(Debug, Clone, Default)]
pub struct MultiProtocolProperties {
    pub webdav: Option<WebDavProperties>,
    pub webapp: Option<WebAppProperties>,
    pub datatx: Option<DataTxProperties>,
    pub additional_protocols: HashMap<String, Value>,
}

impl MultiProtocolProperties {
    /// Combines multiple NormalizedProtocolProperties into one. Picks the first value on
    /// duplicates.
    pub fn merge(self, mut other: Self) -> Self {
        let Self {
            webdav,
            webapp,
            datatx,
            additional_protocols,
        } = self;
        other.additional_protocols.extend(additional_protocols);
        Self {
            webdav: webdav.or(other.webdav),
            webapp: webapp.or(other.webapp),
            datatx: datatx.or(other.datatx),
            additional_protocols: other.additional_protocols,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.webdav.is_none()
            & self.webapp.is_none()
            & self.datatx.is_none()
            & self.additional_protocols.is_empty()
    }
}

impl From<MultiProtocolProperties> for ocm_types::share::Protocol {
    fn from(value: MultiProtocolProperties) -> Self {
        let MultiProtocolProperties {
            webdav,
            webapp,
            datatx,
            additional_protocols,
        } = value;
        ocm_types::share::Protocol {
            name: "multi".to_string(),
            webdav,
            webapp,
            datatx,
            additional_protocols,
            ..Default::default()
        }
    }
}

/// extract protocol properties for a given protocol identifier like `webdav` or `webapp` from a
/// share.
// FIXME this is only usable for additonal or legacy protocol properties.
pub fn get_share_protocol<'a>(
    share: &'a NewShare,
    protocol: &'static str,
) -> Option<&'a serde_json::Map<String, serde_json::Value>> {
    // Allow reading legacy protocol options for backward compatibility
    #[allow(deprecated)]
    let protocol_properties = if share.protocol.name == "multi" {
        share
            .protocol
            .additional_protocols
            .get(protocol)
            .and_then(|p| p.as_object())
    } else if share.protocol.name == protocol
        && let Some(ref options) = share.protocol.options
    {
        Some(options)
    } else {
        None
    };
    protocol_properties
}

pub enum ProtocolError {
    /// Protocol not supported for this share
    NotSupported,
    InvalidProtocolProperties(String),
}

impl From<ProtocolError> for Error {
    fn from(value: ProtocolError) -> Self {
        match value {
            ProtocolError::NotSupported => Error {
                message: "SHARE_PROTOCOL_UNSUPPORTED".to_string(),
                validation_errors: vec![ValidationError {
                    name: None,
                    message: Some("Protocol not suppored for this share".to_string()),
                }],
            },
            ProtocolError::InvalidProtocolProperties(e) => Error {
                message: "INVALID_SHARE_PROTOCOL".to_string(),
                validation_errors: vec![ValidationError {
                    name: None,
                    message: Some(e),
                }],
            },
        }
    }
}
