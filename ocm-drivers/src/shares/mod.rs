//! Repositories to store Shares

#[cfg(feature = "monitor")]
pub mod monitor {

    use ocm_types::common::OcmAddress;
    use ocm_types::share::NewShare;
    use opencloudmesh::drivers::shares::ReceivedShare;
    use opencloudmesh::drivers::shares::ReceivedShareRepo;

    use tokio::sync::broadcast::Receiver;
    use tokio::sync::broadcast::Sender;

    use tokio::sync::broadcast;

    #[derive(Debug, Clone)]
    pub enum ReceivedShareEvent {
        Create(ReceivedShare),
        Update(ReceivedShare),
        Delete(ReceivedShare),
    }

    impl ReceivedShareEvent {
        pub fn get_recipient(&self) -> &OcmAddress {
            &self.as_share().share_with
        }

        fn as_share(&self) -> &NewShare {
            match self {
                ReceivedShareEvent::Create(share) => &share.0,
                ReceivedShareEvent::Update(share) => &share.0,
                ReceivedShareEvent::Delete(share) => &share.0,
            }
        }

        pub fn into_share(self) -> NewShare {
            match self {
                ReceivedShareEvent::Create(share) => share.0,
                ReceivedShareEvent::Update(share) => share.0,
                ReceivedShareEvent::Delete(share) => share.0,
            }
        }
    }

    /// ReceivedShareRepoMonitor wraps a [ReceivedShareRepo] to produce update events
    #[derive(Debug, Clone)]
    pub struct ReceivedShareRepoMonitor<R: ReceivedShareRepo> {
        repo: R,
        channel: Sender<ReceivedShareEvent>,
    }

    impl<R: ReceivedShareRepo> ReceivedShareRepoMonitor<R> {
        pub fn new(repo: R) -> Self {
            let (channel, _) = broadcast::channel(32);
            Self { repo, channel }
        }

        pub fn subscribe(&self) -> Receiver<ReceivedShareEvent> {
            self.channel.subscribe()
        }
    }

    impl<R: ReceivedShareRepo> ReceivedShareRepo for ReceivedShareRepoMonitor<R> {
        async fn insert(
            &self,
            sending_server: ocm_types::share::SendingServer,
            share: ReceivedShare,
        ) -> Result<Option<ReceivedShare>, opencloudmesh::drivers::shares::ShareRepoError> {
            let old_share = self.repo.insert(sending_server, share.clone()).await?;

            let _ = match old_share {
                Some(_) => self.channel.send(ReceivedShareEvent::Update(share)),
                None => self.channel.send(ReceivedShareEvent::Create(share)),
            };
            Ok(old_share)
        }

        fn get(
            &self,
            sending_server: ocm_types::share::SendingServer,
            provider_id: &str,
        ) -> impl std::future::Future<
            Output = Result<ReceivedShare, opencloudmesh::drivers::shares::ShareRepoError>,
        > + std::marker::Send
        + std::marker::Sized {
            self.repo.get(sending_server, provider_id)
        }

        fn get_by_sender(
            &self,
            sender: &ocm_types::common::OcmAddress,
        ) -> impl std::future::Future<
            Output = Result<Vec<ReceivedShare>, opencloudmesh::drivers::shares::ShareRepoError>,
        > + std::marker::Send
        + std::marker::Sized {
            self.repo.get_by_sender(sender)
        }

        fn get_by_recipient(
            &self,
            recipient: &ocm_types::common::OcmAddress,
        ) -> impl std::future::Future<
            Output = Result<Vec<ReceivedShare>, opencloudmesh::drivers::shares::ShareRepoError>,
        > + std::marker::Send
        + std::marker::Sized {
            self.repo.get_by_recipient(recipient)
        }

        async fn remove(
            &self,
            sending_server: ocm_types::share::SendingServer,
            provider_id: &str,
        ) -> Result<ReceivedShare, opencloudmesh::drivers::shares::ShareRepoError> {
            let old_share = self.repo.remove(sending_server, provider_id).await?;
            let _ = self
                .channel
                .send(ReceivedShareEvent::Delete(old_share.clone()));
            Ok(old_share)
        }
    }
}
