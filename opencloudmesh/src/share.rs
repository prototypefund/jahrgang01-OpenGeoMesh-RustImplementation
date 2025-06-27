// 1. create a local share
// 2. send a NewShare Object to the consumer
// 3. Receive response

use ocm_types::share::{NewShare, ShareCreationResponse};

use crate::{
    common::HttpClient,
    discovery::{DiscoveryError, discover},
};

#[derive(Debug)]
pub enum ShareError {
    DiscoveryFailed(DiscoveryError),
    VersionCompatiblity(String),
    RequestError(String),
}

impl From<DiscoveryError> for ShareError {
    fn from(value: DiscoveryError) -> Self {
        Self::DiscoveryFailed(value)
    }
}

pub async fn share(
    client: &impl HttpClient,
    mut new_share: NewShare,
) -> Result<ShareCreationResponse, ShareError> {
    // * if the Receiving Server is trusted
    // TODO check allow list / deny list

    //     The next step is for the Sending Server to additionally discover:

    // * if the Receiving Server supports OCM
    // * if so, which version and with which optional functionality
    // * at which URL
    // * the public key the Receiving Server will use for HTTP Signatures (if any)
    let recieving_server = discover(client, &new_share.share_with).await?;

    // Support for "multi" protocol was introduced in OpenCloudMesh v1.1. Translate "multi webdav"
    // shares to "legacy webdav" shares for v1.0
    // TODO should this be done here or left to the caller?
    try_convert_to_legacy_share(&mut new_share, &recieving_server)?;

    // To create a Share, the Sending Server SHOULD make a HTTP POST request

    // * to the `/shares` path in the Receiving Server's OCM API
    // * using `application/json` as the `Content-Type` HTTP request header
    // * its request body containing a JSON document representing an object with the fields as described below
    // TODO * using TLS
    // * using [httpsig](https://datatracker.ietf.org/doc/html/draft-cavage-http-signatures-12)
    let resp = client
        .post(
            // TODO proper url construction
            &format!("{}/shares", recieving_server.endpoint),
            serde_json::to_value(new_share).unwrap(),
        )
        .await
        .map_err(ShareError::RequestError)?;

    serde_json::from_str(&resp).map_err(|e| ShareError::RequestError(e.to_string()))

    // TODO store the created share somewhere
}

#[allow(deprecated)] // using deprecated api to support legacy protocol versions
fn try_convert_to_legacy_share(
    new_share: &mut NewShare,
    recieving_server: &ocm_types::discovery::Discovery,
) -> Result<(), ShareError> {
    if recieving_server.api_version.starts_with("1.0") && &new_share.protocol.name == "multi" {
        if new_share.protocol.webapp.is_some()
            || new_share.protocol.datatx.is_some()
            || new_share.protocol.additional_protocols.is_some()
        {
            Err(ShareError::VersionCompatiblity(
                "OCM v1.0 does not support multi protocol".to_string(),
            ))?;
        } else if let Some(webdav) = new_share.protocol.webdav.clone() {
            new_share.protocol.name = "webdav".to_string();
            new_share.protocol.options = Some(
                webdav
                    .try_into()
                    .map_err(|e| ShareError::VersionCompatiblity(
                        format!("failed to convert multi webdav share to legacy webdav share to support v1.0 OCM recipient: {}", e))
                    )?,
            );
        }
    };
    Ok(())
}
