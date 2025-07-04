use std::str::FromStr;

use http::{uri::{InvalidUri, Scheme}, Uri};
use ocm_types::discovery::Discovery;

use crate::common::HttpClient;

pub const DISCOVERY_ENDPOINT: &str = "/.well-known/ocm";
pub const LEGACY_DISCOVERY_ENDPOINT: &str = "/ocm-provider";

#[derive(Debug)]
pub enum DiscoveryError {
    InvalidTargetUri(InvalidUri),
    MissingFqdn(String),
    RequestError(String),
    DeserializationFailed(serde_json::Error),
}

impl From<serde_json::Error> for DiscoveryError {
    fn from(value: serde_json::Error) -> Self {
        Self::DeserializationFailed(value)
    }
}

pub async fn discover(
    http_client: &impl HttpClient,
    target: &Uri,
) -> Result<Discovery, DiscoveryError> {
    // FIXME timeout (reasonaable time)
    // At the start of the process, the Discovering Server has either an OCM Address, or just an
    // FQDN from for instance the `recipientProvider` field of an Invite Acceptance Request.


    // Step 2: The Discovering Server SHOULD attempt OCM API discovery a HTTP GET request to `https://<fqdn>/.well-known/ocm`.
    let uri = derive_discovery_endpoint(target, DISCOVERY_ENDPOINT)?;
    let response: Result<String, DiscoveryError> = http_client
        .get(&uri)
        .await
        .map_err(DiscoveryError::RequestError);
    // Step 3: If that results in a valid HTTP response with a valid JSON response body within reasonable time, go to step 7.
    let discovery: Result<Discovery, DiscoveryError> =
        response.and_then(|res: String| serde_json::from_str(&res).map_err(|e| e.into()));
    // Step 4: If not, try a HTTP GET with `https://<fqdn>/ocm-provider` as the URL instead.
    if discovery.is_err() {
        let uri = derive_discovery_endpoint(target, LEGACY_DISCOVERY_ENDPOINT)?;
        let response: Result<String, DiscoveryError> = http_client
            .get(&uri)
            .await
            .map_err(DiscoveryError::RequestError);
        // Step 5: If that results in a valid HTTP response with a valid JSON response body within reasonable time, go to step 7.
        response.and_then(|res: String| serde_json::from_str(&res).map_err(|e| e.into()))
        // Step 6: If not, fail.
    } else {
        // Step 7: The JSON response body is the data that was discovered.
        discovery
    }
}

fn derive_discovery_endpoint(target: &Uri, endpoint_path: &str) -> Result<Uri, DiscoveryError> {
    let default_scheme = Scheme::from_str("https").unwrap();
    let scheme = target.scheme().unwrap_or(&default_scheme);
    let fqdn = target
        .host()
        .ok_or(DiscoveryError::MissingFqdn(target.to_string()))?;
    let port = target.port().map(|p| format!(":{}", p.as_str())).unwrap_or("".to_string());
    let uri = Uri::builder()
        .scheme(scheme.clone())
        .authority(format!("{fqdn}{port}").as_str())
        .path_and_query(endpoint_path)
        .build().unwrap();
    Ok(uri)
}
