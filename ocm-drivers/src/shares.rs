use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use ocm_types::share::NewShare;

pub trait ShareRepo: Send + Sync {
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
            .get(provider_id).cloned()
            .ok_or(ShareRepoError::NotFound))?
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
