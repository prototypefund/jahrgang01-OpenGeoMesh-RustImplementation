use std::sync::{Arc, Mutex};

use uzers::{Users, UsersCache};

use crate::users::{User, UserRepo, UserRepoError};

#[derive(Clone)]
pub struct UnixUserRepo {
    users: Arc<Mutex<UsersCache>>,
}

impl UnixUserRepo {
    fn new() -> Self {
        Self {
            users: Arc::new(Mutex::new(UsersCache::new())),
        }
    }
}

impl Default for UnixUserRepo {
    fn default() -> Self {
        Self::new()
    }
}

impl From<Arc<uzers::User>> for User {
    fn from(value: Arc<uzers::User>) -> Self {
        Self {
            id: value.name().to_string_lossy().to_string(),
            name: value.name().to_string_lossy().to_string(),
        }
    }
}

impl UserRepo for UnixUserRepo {
    async fn insert(
        &self,
        _user: crate::users::User,
    ) -> Result<Option<crate::users::User>, crate::users::UserRepoError> {
        unimplemented!("UnixUserRepo is readonly!")
    }

    async fn get(&self, user_id: &str) -> Result<crate::users::User, crate::users::UserRepoError> {
        if user_id == "root" {
            Err(UserRepoError::NotFound("root".to_string()))?
        };
        Ok(self
            .users
            .lock()?
            .get_user_by_name(user_id)
            .ok_or(UserRepoError::NotFound(user_id.to_string()))?
            .into())
    }

    async fn remove(
        &self,
        _user_id: &str,
    ) -> Result<crate::users::User, crate::users::UserRepoError> {
        unimplemented!("UnixUserRepo is readonly!")
    }
}
