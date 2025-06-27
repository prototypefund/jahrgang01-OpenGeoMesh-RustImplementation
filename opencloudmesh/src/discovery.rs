use ocm_types::discovery::Discovery;

#[derive(Debug)]
pub enum DiscoveryError {
    MissingFqdn(String),
    RequestError(String),
    DeserializationFailed(serde_json::Error),
}

impl From<serde_json::Error> for DiscoveryError {
    fn from(value: serde_json::Error) -> Self {
        Self::DeserializationFailed(value)
    }
}

pub trait HttpClient {
    fn get(
        &self,
        url: String,
    ) -> impl std::future::Future<Output = Result<String, String>> + std::marker::Send + std::marker::Sized;
}

pub async fn discover(
    http_client: impl HttpClient,
    target: &str,
) -> Result<Discovery, DiscoveryError> {
    // FIXME timeout (reasonaable time)
    // At the start of the process, the Discovering Server has either an OCM Address, or just an
    // FQDN from for instance the `recipientProvider` field of an Invite Acceptance Request.

    // Step 1: In case it has an OCM Address, it should first extract `<fqdn>` from it (the part after the last `@` sign).
    let fqdn = target
        .split("@")
        .last()
        .ok_or(DiscoveryError::MissingFqdn(target.to_string()))?;
    // Step 2: The Discovering Server SHOULD attempt OCM API discovery a HTTP GET request to `https://<fqdn>/.well-known/ocm`.
    let response: Result<String, DiscoveryError> = http_client
        .get(format!("https://{fqdn}/.well-known/ocm"))
        .await
        .map_err(DiscoveryError::RequestError);
    // Step 3: If that results in a valid HTTP response with a valid JSON response body within reasonable time, go to step 7.
    let discovery: Result<Discovery, DiscoveryError> =
        response.and_then(|res: String| serde_json::from_str(&res).map_err(|e| e.into()));
    // Step 4: If not, try a HTTP GET with `https://<fqdn>/ocm-provider` as the URL instead.
    if discovery.is_err() {
        let response: Result<String, DiscoveryError> = http_client
            .get(format!("https://{fqdn}/ocm-provider"))
            .await
            .map_err(DiscoveryError::RequestError);
        // Step 5: If that results in a valid HTTP response with a valid JSON response body within reasonable time, go to step 7.
        response.and_then(|res: String| serde_json::from_str(&res).map_err(|e| e.into()))
        // Step 6: If not, fail.
    }else{
        // Step 7: The JSON response body is the data that was discovered.
        discovery
    }
}
