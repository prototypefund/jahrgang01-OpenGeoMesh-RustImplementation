// SPDX-FileCopyrightText: 2026 Matthias Kraus <info@opengeomesh.org>
//
// SPDX-License-Identifier: LGPL-3.0-or-later

use std::sync::{Arc, Mutex};

use crate::users::{User, UserRepo, UserRepoError};
use uzers::{Users, UsersCache};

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

struct UzersUser(Arc<uzers::User>);

impl From<UzersUser> for User {
    fn from(value: UzersUser) -> Self {
        Self {
            id: value.0.name().to_string_lossy().to_string(),
            name: value.0.name().to_string_lossy().to_string(),
        }
    }
}

impl UserRepo for UnixUserRepo {
    async fn insert(&self, _user: User) -> Result<Option<User>, UserRepoError> {
        unimplemented!("UnixUserRepo is readonly!")
    }

    async fn get(&self, user_id: &str) -> Result<User, UserRepoError> {
        if user_id == "root" {
            Err(UserRepoError::NotFound("root".to_string()))?
        };
        Ok(self
            .users
            .lock()?
            .get_user_by_name(user_id)
            .map(UzersUser)
            .ok_or(UserRepoError::NotFound(user_id.to_string()))?
            .into())
    }

    async fn remove(&self, _user_id: &str) -> Result<User, UserRepoError> {
        unimplemented!("UnixUserRepo is readonly!")
    }
}
