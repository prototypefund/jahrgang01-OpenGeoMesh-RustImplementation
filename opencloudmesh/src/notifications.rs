use http::{uri::{Builder, InvalidUri}, StatusCode, Uri};
use ocm_drivers::shares::ShareRepo;
use ocm_types::{error::Error, notification::NewNotification, share::SendingServer};

use crate::{
    common::HttpClient,
    discovery::{DiscoveryError, discover},
};

pub const NOTIFICATION_ENDPOINT: &str = "/notifications";

#[derive(Debug)]
pub enum NotificationError {
    DiscoveryFailed(DiscoveryError),
    InvalidOcmEndpoint(InvalidUri),
    SerdeError(serde_json::Error),
    RequestError(String),
}

impl From<serde_json::Error> for NotificationError {
    fn from(value: serde_json::Error) -> Self {
        Self::SerdeError(value)
    }
}

impl From<DiscoveryError> for NotificationError {
    fn from(value: DiscoveryError) -> Self {
        Self::DiscoveryFailed(value)
    }
}

pub async fn send_notification(
    client: &impl HttpClient,
    destination_fqdn: &Uri,
    notification: NewNotification,
) -> Result<String, NotificationError> {
    let receiving_server = discover(client, destination_fqdn).await?;
    let receiving_server_endpoint: Uri = receiving_server
        .endpoint.as_str()
        .try_into()
        .map_err(NotificationError::InvalidOcmEndpoint)?;

    let path = receiving_server_endpoint
        .path()
        .strip_suffix("/")
        .unwrap_or(receiving_server_endpoint.path())
        .to_string();
    client
        .post(
            &Builder::from(receiving_server_endpoint)
                .path_and_query(path + NOTIFICATION_ENDPOINT)
                .build()
                .unwrap(),
            serde_json::to_value(notification)?,
        )
        .await
        .map_err(NotificationError::RequestError)
}

pub async fn receive_notification<S: ShareRepo, R: ShareRepo>(
    sent_shares: &S,
    received_shares: &R,
    sending_server: SendingServer,
    notification: NewNotification,
) -> Result<(), (StatusCode, Error)> {
    // TODO check http-sig
    // TODO check if correct secret or token is included?
    // spec is unfortunately very thin regarding notifications
    // look at https://github.com/nextcloud/server/blob/master/apps/federatedfilesharing/lib/OCM/CloudFederationProviderFiles.php#L229
    // https://github.com/nextcloud/server/blob/master/apps/cloud_federation_api/lib/Controller/RequestHandlerController.php#L340
    match notification.notification_type.as_str() {
        "SHARE_ACCEPTED" => {
            // TODO "Should this be reflected via states of a share? Can I depend on the SHARE_ACCEPTED notification to be sent at some point?")
            Ok(())
        }
        "SHARE_DECLINED" => sent_shares
            .remove(sending_server, &notification.provider_id)
            .await
            .map(|_| ())
            .map_err(|e| match e {
                ocm_drivers::shares::ShareRepoError::NotFound => (
                    StatusCode::NOT_FOUND,
                    Error {
                        message: "Share not found".to_string(),
                        validation_errors: vec![],
                    },
                ),
            }),
        "SHARE_UNSHARED" => received_shares
            .remove(sending_server, &notification.provider_id)
            .await
            .map(|_| ())
            .map_err(|e| match e {
                ocm_drivers::shares::ShareRepoError::NotFound => (
                    StatusCode::NOT_FOUND,
                    Error {
                        message: "Share not found".to_string(),
                        validation_errors: vec![],
                    },
                ),
            }),
        "USER_REMOVED" if &notification.resource_type == "user" => {
            for share in received_shares
                .get_by_sender(&notification.provider_id)
                .await
                .map_err(|e| match e {
                    ocm_drivers::shares::ShareRepoError::NotFound => (
                        StatusCode::NOT_FOUND,
                        Error {
                            message: "Share not found".to_string(),
                            validation_errors: vec![],
                        },
                    ),
                })?
                // TODO switch to stream to delete multiple shares concurrently?
                .iter()
            {
                sent_shares.remove(sending_server.clone(), &share.provider_id).await.map_err(|_| {
                    (
                        StatusCode::INTERNAL_SERVER_ERROR,
                        Error {
                            message: "Failed to delete received shares from sender".to_string(),
                            validation_errors: vec![],
                        },
                    )
                })?;
            }

            Ok(())
        }
        _ => Err((
            StatusCode::NOT_ACCEPTABLE,
            Error {
                message: "Unkown notification type".to_string(),
                validation_errors: vec![],
            },
        )),
    }
}

#[cfg(test)]
mod tests {
    use http::Uri;
    use ocm_drivers::shares::InMemoryShareRepo;
    use ocm_types::{discovery::Discovery, share::{NewShare, WebDavPermissions}};


    use super::*;

    struct TestClient<R: ShareRepo, S: ShareRepo> {
        pub received_shares: R,
        pub sent_shares: S,
    }

    impl TestClient<InMemoryShareRepo, InMemoryShareRepo> {
        fn new() -> Self {
            Self {
                received_shares: InMemoryShareRepo::default(),
                sent_shares: InMemoryShareRepo::default(),
            }
        }
    }

    impl HttpClient for TestClient<InMemoryShareRepo, InMemoryShareRepo> {
        async fn get(&self, url: &Uri) -> Result<String, String> {
            match url.to_string().as_str() {
                "https://test-receiver.example.org/.well-known/ocm" => {
                    Ok(serde_json::to_string(&Discovery {
                        enabled: true,
                        api_version: "1.2.0".to_string(),
                        endpoint: "https://test-receiver.example.org".to_string(),
                        provider: Some("Test Receiver".to_string()),
                        resource_types: vec![],
                        capabilities: None,
                        criteria: None,
                        public_key: None,
                    })
                    .unwrap())
                }
                "https://test-provider.example.org/.well-known/ocm" => {
                    Ok(serde_json::to_string(&Discovery {
                        enabled: true,
                        api_version: "1.2.0".to_string(),
                        endpoint: "https://test-provider.example.org".to_string(),
                        provider: Some("Test Provider".to_string()),
                        resource_types: vec![],
                        capabilities: None,
                        criteria: None,
                        public_key: None,
                    })
                    .unwrap())
                }
                _ => Err("NOT_FOUND".to_string()),
            }
        }

        async fn post(&self, url: &Uri, body: serde_json::Value) -> Result<String, String> {
            match url.to_string().as_str() {
                "https://test-receiver.example.org/notifications" => receive_notification(
                    &self.sent_shares,
                    &self.received_shares,
                    // FIXME How to get the sending server from notifications??
                    "test-provider.example.org".into(),
                    serde_json::from_value(body).unwrap(),
                )
                .await
                .map(|ok| serde_json::to_string(&ok).unwrap())
                .map_err(|(_code, err)| serde_json::to_string(&err).unwrap()),
                "https://test-provider.example.org/notifications" => receive_notification(
                    &self.sent_shares,
                    &self.received_shares,
                    // FIXME How to get the sending server from notifications??
                    "test-provider.example.org".into(),
                    serde_json::from_value(body).unwrap(),
                )
                .await
                .map(|ok| serde_json::to_string(&ok).unwrap())
                .map_err(|(_code, err)| serde_json::to_string(&err).unwrap()),
                _ => Err("NOT_FOUND".to_string()),
            }
        }
    }

    #[tokio::test]
    async fn send_receive_share_declined() {
        let client = TestClient::new();

        let notification_share_declined = NewNotification {
            notification_type: "SHARE_DECLINED".to_string(),
            resource_type: "file".to_string(),
            provider_id: "test-share".to_string(),
            notification: None,
        };

        // check if notification SHARE_DECLINED failes if notification does not exist
        send_notification(
            &client,
            &"test-provider.example.org".try_into().unwrap(),
            notification_share_declined.clone(),
        )
        .await
        .expect_err("There are no shares, SHARE_DECLINED notification should have failed!");


        let new_share = NewShare {
            share_with: "recipient@test-receiver.example.org".to_string(),
            name: "Test Share".to_string(),
            description: None,
            provider_id: "test-share".to_string(),
            owner: "owner@test-provider.example.org".to_string(),
            sender: "owner@test-provider.example.org".to_string(),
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

        client.sent_shares.insert("test-provider.example.org".into(), new_share).await.unwrap();
        send_notification(
            &client,
            &"test-provider.example.org".try_into().unwrap(),
            notification_share_declined,
        )
        .await.expect("Notification should have been successful");
    }
}
