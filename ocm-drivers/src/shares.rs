use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use ocm_types::share::NewShare;

pub trait ShareRepo: Clone + Send + Sync {
    fn insert(
        &self,
        share: NewShare,
    ) -> impl std::future::Future<Output = Result<Option<NewShare>, ShareRepoError>>
    + std::marker::Send
    + std::marker::Sized;
    fn get(
        &self,
        provider_id: &str,
    ) -> impl std::future::Future<Output = Result<NewShare, ShareRepoError>>
    + std::marker::Send
    + std::marker::Sized;
    fn get_by_sender(
        &self,
        recipient: &str,
    ) -> impl std::future::Future<Output = Result<Vec<NewShare>, ShareRepoError>>
    + std::marker::Send
    + std::marker::Sized;
    fn remove(
        &self,
        provider_id: &str,
    ) -> impl std::future::Future<Output = Result<NewShare, ShareRepoError>>
    + std::marker::Send
    + std::marker::Sized;
}

#[derive(Debug, Clone)]
pub enum ShareRepoError {
    NotFound,
}

#[derive(Debug, Clone, Default)]
pub struct InMemoryShareRepo {
    map: Arc<Mutex<HashMap<String, NewShare>>>,
}

impl ShareRepo for InMemoryShareRepo {
    async fn insert(&self, share: NewShare) -> Result<Option<NewShare>, ShareRepoError> {
        Ok(self
            .map
            .lock()
            .unwrap()
            // FIXME the share id should contain the provider_fqdn
            .insert(share.provider_id.clone(), share))
    }

    async fn get(&self, provider_id: &str) -> Result<NewShare, ShareRepoError> {
        Ok(self
            .map
            .lock()
            .unwrap()
            .get(provider_id)
            .cloned()
            .ok_or(ShareRepoError::NotFound))?
    }

    async fn get_by_sender(&self, recipient: &str) -> Result<Vec<NewShare>, ShareRepoError> {
        Ok(self
            .map
            .lock()
            .unwrap()
            .values()
            .filter(|share| share.sender == recipient)
            .cloned()
            .collect())
    }

    async fn remove(&self, provider_id: &str) -> Result<NewShare, ShareRepoError> {
        Ok(self
            .map
            .lock()
            .unwrap()
            .remove(provider_id)
            .ok_or(ShareRepoError::NotFound))?
    }
}
