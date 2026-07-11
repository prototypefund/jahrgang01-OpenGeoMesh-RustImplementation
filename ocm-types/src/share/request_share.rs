use serde::{Deserialize, Serialize};

use crate::common::OcmAddress;

///If the Receiving Party knows of a resource that has not yet
// been shared, the Receiving Party MAY make an HTTP POST request
/// * to the `/request-share` path in the Sending Server's OCM API
/// * using `application/json` as the `Content-Type` HTTP request
///   header
/// * its request body containing a JSON document representing an
///   object with the fields as described below
/// * using TLS
/// * using httpsig [RFC9421]
///
/// After receiving a request for a Share, the Sending Party MAY
/// send a Share Creation Notification to the Receiving Party
/// using the OCM address in the shareWith field.
#[derive(Debug, PartialEq, Eq, Default, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RequestShare {
    /// OCM Address of the user who will be requested to share
    /// the resource.
    pub owner: OcmAddress,
    /// OCM Address of the user, group or federation that wants to
    /// receive a share of the resource.
    /// Example: "51dc30ddc473d43a6011e9ebba6ca770@cloud.example.org"
    pub share_with: OcmAddress,
    /// A unique identifier for the resource.
    /// Example: 1234567890abcdef or https://cloud.example.org/files/data.txt
    pub share: String,
}
