// 1. create a local share
// 2. send a NewShare Object to the consumer
// 3. Receive response

use http::{
    StatusCode, Uri,
    uri::{Builder, InvalidUri},
};
use ocm_types::{
    common::ShareType,
    discovery::{Capability, Criterium, Discovery},
    error::{Error, ValidationError},
    share::{NewShare, SendingServer, ShareCreationResponse},
};
use serde::Serialize;

use crate::{
    common::HttpClient,
    drivers::{
        resources::Resource,
        shares::{SentShareRepo, ShareRepo, ShareRepoError},
        users::{UserRepo, UserRepoError},
    },
};

/// Uri for sending or receiving shares
pub const SHARE_ENDPOINT: &str = "/shares";

#[derive(Debug, Clone, Serialize)]
#[serde(into = "Error")]
// Errors when receiving shares.
pub enum ReceiveShareError {
    InvalidShareWith(String),
    UserNotFound { user: String },
    UnsupportedShare(String),
    InvalidSender(String),
    MissingHttpSignature,
    InvalidHttpSignature,
}

impl From<ReceiveShareError> for Error {
    fn from(value: ReceiveShareError) -> Self {
        match value {
            ReceiveShareError::UserNotFound { user } => Error {
                message: format!("User {user} does not exist"),
                validation_errors: vec![],
            },
            ReceiveShareError::UnsupportedShare(message) => Error {
                message,
                validation_errors: vec![],
            },
            ReceiveShareError::InvalidShareWith(share_with) => Error {
                message: format!("INVALID_SHARE_WITH {share_with}"),
                validation_errors: vec![],
            },
            ReceiveShareError::InvalidSender(sender) => Error {
                message: format!("INVALID_SENDER {sender}"),
                validation_errors: vec![],
            },
            ReceiveShareError::MissingHttpSignature => Error {
                message: "MISSING_HTTP_SIGNATURE".to_string(),
                validation_errors: vec![],
            },
            ReceiveShareError::InvalidHttpSignature => Error {
                message: "INVALID_HTTP_SIGNATURE".to_string(),
                validation_errors: vec![ValidationError {
                    name: None,
                    message: Some(
                        "Sending Server from the http signature must match the FQDN of the sender"
                            .to_string(),
                    ),
                }],
            },
        }
    }
}

// TODO should this be moved to ocm-server-axum?
impl ReceiveShareError {
    pub fn status_code(&self) -> StatusCode {
        match self {
            ReceiveShareError::InvalidShareWith(_) => StatusCode::NOT_ACCEPTABLE,
            ReceiveShareError::UserNotFound { .. } => StatusCode::NOT_FOUND,
            ReceiveShareError::UnsupportedShare(_) => StatusCode::NOT_ACCEPTABLE,
            ReceiveShareError::InvalidSender(_) => StatusCode::NOT_ACCEPTABLE,
            ReceiveShareError::MissingHttpSignature => StatusCode::UNAUTHORIZED,
            ReceiveShareError::InvalidHttpSignature => StatusCode::UNAUTHORIZED,
        }
    }
}

impl From<UserRepoError> for ReceiveShareError {
    fn from(value: UserRepoError) -> Self {
        match value {
            UserRepoError::RepoAccessFailed => todo!(),
            UserRepoError::NotFound(user) => ReceiveShareError::UserNotFound { user },
        }
    }
}

impl From<ShareRepoError> for ReceiveShareError {
    fn from(value: ShareRepoError) -> Self {
        match value {
            ShareRepoError::NotFound => panic!("This should not happen"),
        }
    }
}

/// Receive a share from a remote sender.
///
/// If the received share is acceptable the share is stored in the provided [ShareRepo].
/// Success or Errors are returned as OCM Types.
///
/// * `share_repo` acceptable received shares are stored in this share repo
/// * `user_repo` the provided [UserRepo] is used to check if the recipient exists on this server.
/// * `ocm_server_fqdn` the fqdn of the OCM Server is used to check if the fqdn of the recipient matches.
/// * `new_share` the received share
/// * `criteria` what to check when validating the `new_share`
///   Server provided in `authenticated_sending_server`
/// * `authenticated_sending_server` Sending Server authenticated based on the request http
///   signature. Authentication must be guaranteed by the caller!
// FIXME differentiate SendingServer and AuthenticatedSendingServer via types
pub async fn receive_share<S: ShareRepo, U: UserRepo>(
    share_repo: &S,
    user_repo: &U,
    ocm_server_fqdn: &str,
    new_share: NewShare,
    criteria: Vec<Criterium>,
    authenticated_sending_server: Option<SendingServer>,
) -> Result<ShareCreationResponse, ReceiveShareError> {
    let sending_server = new_share.sending_server();

    // check if
    // TODO check if receiver supports share type
    // TODO no keypair is trusted or discoverable from the FQDN part of the sender field in the request body

    if criteria.contains(&Criterium::HttpRequestSignatures) {
        match authenticated_sending_server {
            // the HTTP Signature is missing
            None => {
                Err(ReceiveShareError::MissingHttpSignature)?;
            }
            // the keypair used to generate the HTTP Signature doesn't match the one
            // trusted or discoverable from the FQDN part of the sender field in the
            // request body
            Some(authenticated_sending_server)
                if sending_server != authenticated_sending_server =>
            {
                dbg!(&sending_server, &authenticated_sending_server);
                Err(ReceiveShareError::InvalidHttpSignature)?;
            }
            Some(_) => (),
        }
    }

    // TODO the Sending Server is denylisted
    // TODO the Sending Server is not allowlisted
    // TODO the Sending Party is not trusted by the Receiving Party (e.g. no Invite was exchanged and/or the Sending Party's OCM Address does not appear in the Receiving Party's address book)
    // TODO the Receiving Server is unable to act as an API client for (any of) the protocol(s) listed for accessing the resource
    // TODO an initial check shows that the resource cannot successfully accessed through (any of) the protocol(s) listed

    // check if the fqdn of the recipient matches the fqdn of this server
    // TODO is this check necessary? or should this be omitted to enable webfinger aliases?
    if new_share.share_with.get_server_url() != ocm_server_fqdn {
        Err(ReceiveShareError::InvalidShareWith(format!(
            "Recipient FQDN '{}' must match FQDN of this OCM Server '{}'",
            new_share.share_with.get_server_url(),
            ocm_server_fqdn
        )))?
    };

    let recipient_user_id = new_share.share_with.get_identifier();

    let recipient = if new_share.share_type == ShareType::User {
        // check if recipient exists
        user_repo.get(recipient_user_id).await?
    } else {
        Err(ReceiveShareError::UnsupportedShare(
            "Currently only share type 'user' is supported!".to_string(),
        ))?
    };

    // TODO check if recipient may receive shares

    // store received share
    share_repo.insert(sending_server, new_share).await?;

    // TODO receiving party notification (inform recipient about received share, optional decision
    // to accept / reject share)

    Ok(ShareCreationResponse {
        recipient_display_name: Some(recipient.name),
    })
}

/// Send a share to some remote recipient.
///
/// Discovers the receiving server based on the FQDN of the recipient given in "share_with",
/// checks preconditions for sending the share and notifies the receiving server about the share.
///
/// Tries to convert webdav shares to legacy protocal format for receiving OCM servers with version
/// < 1.1.0
///
/// On success the share is stored in the provided [ShareRepo]
pub async fn send_share<R: Resource, S: SentShareRepo<ResourceType = R>>(
    client: &impl HttpClient,
    sent_shares: &S,
    receiving_server: &Discovery,
    mut new_share: NewShare,
    resource: R,
) -> Result<ShareCreationResponse, SendShareError> {
    // * if the Receiving Server is trusted
    // TODO check allow list / deny list

    // The next step is for the Sending Server to additionally discover:

    // * if the Receiving Server supports OCM
    // * if so, which version and with which optional functionality
    // * at which URL
    // * the public key the Receiving Server will use for HTTP Signatures (if any)
    let receiving_server_endpoint: Uri = receiving_server
        .end_point
        .as_str()
        .try_into()
        .map_err(SendShareError::InvalidOcmEndpoint)?;

    // TODO decide if this check is actually necessary or complicates webfinger redirect setups
    if !new_share.share_with.get_server_url().ends_with(
        receiving_server_endpoint
            .authority()
            .map(|host| host.as_str())
            .unwrap_or(""),
    ) {
        Err(SendShareError::InvalidShareWith(format!(
            "FQDN of shareWith must match receiving server: {} <-> {}",
            receiving_server_endpoint
                .authority()
                .map(|host| host.as_str())
                .unwrap_or(""),
            new_share.share_with
        )))?
    }

    if !receiving_server.enabled {
        Err(SendShareError::RecievingServerNotEnabled)?
    };

    // Support for "multi" protocol was introduced in OpenCloudMesh v1.1. Translate "multi webdav"
    // shares to "legacy webdav" shares if "protocol-object" is not supported bei the server.
    // TODO should this be done here or left to the caller?
    try_convert_to_legacy_share(&mut new_share, receiving_server)?;

    // To create a Share, the Sending Server SHOULD make a HTTP POST request

    // * to the `/shares` path in the Receiving Server's OCM API
    // * using `application/json` as the `Content-Type` HTTP request header
    // * its request body containing a JSON document representing an object with the fields as described below
    // FIXME check if http fallback is allowed or leave this to the HTTP Client??
    // * using TLS
    // * using [httpsig](https://datatracker.ietf.org/doc/html/draft-cavage-http-signatures-12)
    let scheme = receiving_server_endpoint
        .scheme_str()
        .unwrap_or("https")
        .to_owned();
    let path = receiving_server_endpoint
        .path()
        .strip_suffix("/")
        .unwrap_or(receiving_server_endpoint.path())
        .to_string();
    let resp = client
        .post(
            &Builder::from(receiving_server_endpoint)
                .scheme(scheme.as_str())
                .path_and_query(path + SHARE_ENDPOINT)
                .build()
                .unwrap(),
            serde_json::to_value(&new_share).unwrap(),
        )
        .await
        .map_err(SendShareError::RequestError)?;

    let share_creation_response: ShareCreationResponse =
        serde_json::from_str(&resp).map_err(|e| SendShareError::RequestError(e.to_string()))?;

    // store the created share
    sent_shares.insert(new_share, resource).await?;

    Ok(share_creation_response)
}

#[derive(Debug)]
/// Errors when sending a share.
pub enum SendShareError {
    InvalidOcmEndpoint(InvalidUri),
    RecievingServerNotEnabled,
    VersionCompatiblity(String),
    RequestError(String),
    StoringShareFailed(ShareRepoError),
    InvalidShareWith(String),
    InvalidSender(),
}

impl SendShareError {
    pub fn status_code(&self) -> http::StatusCode {
        match self {
            SendShareError::RecievingServerNotEnabled => http::StatusCode::BAD_GATEWAY,
            SendShareError::VersionCompatiblity(_) => http::StatusCode::BAD_GATEWAY,
            SendShareError::RequestError(_) => http::StatusCode::BAD_GATEWAY,
            SendShareError::StoringShareFailed(_) => http::StatusCode::INTERNAL_SERVER_ERROR,
            SendShareError::InvalidShareWith(_) => http::StatusCode::NOT_ACCEPTABLE,
            SendShareError::InvalidSender() => http::StatusCode::NOT_ACCEPTABLE,
            SendShareError::InvalidOcmEndpoint(_) => http::StatusCode::NOT_ACCEPTABLE,
        }
    }
}

impl From<SendShareError> for ocm_types::error::Error {
    fn from(value: SendShareError) -> Self {
        match value {
            SendShareError::RecievingServerNotEnabled => Error {
                message: "DISABLED_OCM_SERVER".to_string(),
                validation_errors: vec![],
            },
            SendShareError::VersionCompatiblity(v) => Error {
                message: "UNSUPPORTED_OCM_VERSION".to_string(),
                validation_errors: vec![ValidationError {
                    name: Some("UNSUPPORTED_OCM_VERSION".to_string()),
                    message: Some(v),
                }],
            },
            SendShareError::RequestError(e) => Error {
                message: "REQUEST_ERROR".to_string(),
                validation_errors: vec![ValidationError {
                    name: Some("OCM Server rejected request".to_string()),
                    message: Some(e.to_string()),
                }],
            },
            SendShareError::StoringShareFailed(_share_repo_error) => Error {
                message: "STORAGE_ERROR".to_string(),
                validation_errors: vec![ValidationError {
                    name: Some("Failed to store sent share".to_string()),
                    // TODO include share_repo_error
                    message: None,
                }],
            },
            SendShareError::InvalidSender() => Error {
                message: "INVALID_SENDER".to_string(),
                validation_errors: vec![],
            },
            SendShareError::InvalidShareWith(e) => Error {
                message: "INVALID_RECIPIENT".to_string(),
                validation_errors: vec![ValidationError {
                    name: None,
                    message: Some(e.to_string()),
                }],
            },
            SendShareError::InvalidOcmEndpoint(e) => Error {
                message: "INVALID_OCM_ENDPOINT".to_string(),
                validation_errors: vec![ValidationError {
                    name: Some("INVALID_OCM_ENDPOINT".to_string()),
                    message: Some(e.to_string()),
                }],
            },
        }
    }
}

impl From<ShareRepoError> for SendShareError {
    fn from(value: ShareRepoError) -> Self {
        Self::StoringShareFailed(value)
    }
}

#[allow(deprecated)] // using deprecated api to support legacy protocol versions
fn try_convert_to_legacy_share(
    new_share: &mut NewShare,
    recieving_server: &ocm_types::discovery::Discovery,
) -> Result<(), SendShareError> {
    if recieving_server
        .capabilities
        .as_ref()
        .is_none_or(|c| !c.contains(&Capability::ProtocolObject))
        && &new_share.protocol.name == "multi"
    {
        if new_share.protocol.webapp.is_some()
            || new_share.protocol.datatx.is_some()
            || !new_share.protocol.additional_protocols.is_empty()
        {
            Err(SendShareError::VersionCompatiblity(
                "OCM v1.0 does not support multi protocol".to_string(),
            ))?;
        } else if let Some(webdav) = new_share.protocol.webdav.clone() {
            new_share.protocol.name = "webdav".to_string();
            new_share.protocol.options = Some(
                webdav
                    .try_into()
                    .map_err(|e| SendShareError::VersionCompatiblity(
                        format!("failed to convert multi webdav share to legacy webdav share to support v1.0 OCM recipient: {e}"))
                    )?,
            );
        }
    };
    Ok(())
}

#[cfg(test)]
mod tests {
    use http::Uri;
    use ocm_types::{discovery::Discovery, share::WebDavPermissions};

    use crate::drivers::{
        shares::{InMemorySentShareRepo, InMemoryShareRepo},
        users::{InMemoryUserRepo, User},
    };

    use super::*;

    struct TestClient<U: UserRepo, R: ShareRepo, S: SentShareRepo> {
        pub users: U,
        pub received_shares: R,
        pub sent_shares: S,
    }

    impl TestClient<InMemoryUserRepo, InMemoryShareRepo, InMemorySentShareRepo<TestResource>> {
        fn new() -> Self {
            Self {
                users: InMemoryUserRepo::default(),
                received_shares: InMemoryShareRepo::default(),
                sent_shares: InMemorySentShareRepo::default(),
            }
        }
    }

    #[derive(Debug, Clone, Default, PartialEq, PartialOrd, Serialize)]
    struct TestResource();

    impl Resource for TestResource {
        const RESOURCE_TYPE: &str = "test-resource";

        fn uri(&self) -> &str {
            "example.org/test-resource"
        }

        fn name(&self) -> &str {
            "TestResource"
        }
    }

    impl HttpClient
        for TestClient<InMemoryUserRepo, InMemoryShareRepo, InMemorySentShareRepo<TestResource>>
    {
        async fn get(&self, _url: &Uri) -> Result<String, String> {
            println!("Sharing tests should not require discovery");
            Err("NOT_FOUND".to_string())
        }

        async fn post(&self, url: &Uri, body: serde_json::Value) -> Result<String, String> {
            match url.to_string().as_str() {
                "https://test-receiver.example.org/shares" => receive_share(
                    &self.received_shares,
                    &self.users,
                    "test-receiver.example.org",
                    serde_json::from_value(body).unwrap(),
                    vec![Criterium::HttpRequestSignatures],
                    Some("test-provider.example.org".into()),
                )
                .await
                .map(|ok| serde_json::to_string(&ok).unwrap())
                .map_err(|err| serde_json::to_string(&err).unwrap()),
                _ => Err("NOT_FOUND".to_string()),
            }
        }
    }

    #[tokio::test]
    async fn send_receive_share_with_endpoint_scheme() {
        let discovery = Discovery {
            enabled: true,
            api_version: "1.2.0".to_string(),
            end_point: "https://test-receiver.example.org".to_string(),
            provider: Some("Test Receiver".to_string()),
            capabilities: Some(vec![Capability::ProtocolObject]),
            ..Default::default()
        };
        let http_client = TestClient::new();
        send_receive_share(http_client, &discovery).await;
    }

    #[tokio::test]
    async fn send_receive_share_without_endpoint_scheme() {
        let discovery = Discovery {
            enabled: true,
            api_version: "1.2.0".to_string(),
            end_point: "test-receiver.example.org".to_string(),
            provider: Some("Test Receiver".to_string()),
            capabilities: Some(vec![Capability::ProtocolObject]),
            ..Default::default()
        };
        let http_client = TestClient::new();
        send_receive_share(http_client, &discovery).await;
    }

    async fn send_receive_share(
        http_client: TestClient<
            InMemoryUserRepo,
            InMemoryShareRepo,
            InMemorySentShareRepo<TestResource>,
        >,
        receiving_server: &Discovery,
    ) {
        let new_share = NewShare {
            share_with: "recipient@test-receiver.example.org".try_into().unwrap(),
            name: "Test Share".to_string(),
            description: None,
            provider_id: "test".to_string(),
            owner: "owner@test-provider.example.org".try_into().unwrap(),
            sender: "owner@test-provider.example.org".try_into().unwrap(),
            owner_display_name: None,
            sender_display_name: None,
            share_type: ocm_types::common::ShareType::User,
            resource_type: "file".to_string(),
            expiration: None,
            code: Some("asdf".to_string()),
            protocol: ocm_types::share::Protocol {
                name: "multi".to_string(),
                webdav: Some(ocm_types::share::WebDavProperties {
                    uri: "example.org/".to_string(),
                    shared_secret: Some("password".to_string()),
                    permissions: vec![WebDavPermissions::Read],
                    requirements: vec![],
                }),
                ..Default::default()
            },
        };

        // check if share for non-existing recipient is rejected
        send_share(
            &http_client,
            &http_client.sent_shares,
            receiving_server,
            new_share.clone(),
            TestResource(),
        )
        .await
        .expect_err("Share to non-existing recipient should be rejected");

        http_client
            .users
            .insert(User {
                id: "recipient".to_string(),
                name: "Receiving Party".to_string(),
            })
            .await
            .unwrap();
        // check if share for recipient is successfully created
        send_share(
            &http_client,
            &http_client.sent_shares,
            receiving_server,
            new_share.clone(),
            TestResource(),
        )
        .await
        .expect("Share should have been created");

        // check if sent share is stored
        let sent_share = http_client
            .sent_shares
            .get(&new_share.provider_id)
            .await
            .expect("Sent share was not stored");
        assert_eq!((new_share.clone(), TestResource()), sent_share);

        // check if received share is stored
        let received_share = http_client
            .received_shares
            .get("test-provider.example.org".into(), &new_share.provider_id)
            .await
            .expect("Received share was not stored");
        assert_eq!(new_share, received_share);
    }
}
