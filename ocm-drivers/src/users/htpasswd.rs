// SPDX-FileCopyrightText: 2026 Matthias Kraus <info@opengeomesh.org>
//
// SPDX-License-Identifier: LGPL-3.0-or-later

use std::{collections::HashSet, io::Read};

use crate::users::{User, UserRepo, UserRepoError};

#[derive(Debug, Clone)]
pub struct HtpasswdUserRepo {
    users: HashSet<String>,
}

impl HtpasswdUserRepo {
    pub fn new(file: &mut impl Read) -> Self {
        let mut raw_data = String::new();
        file.read_to_string(&mut raw_data)
            .expect("Unable to read htpasswd file!");

        let users: HashSet<String> = raw_data
            .split_terminator("\n")
            .flat_map(|line| {
                dbg!(line);
                if line.starts_with('#') {
                    None
                } else if let Some((user, _)) = line.split_once(':') {
                    Some(user.to_string())
                } else {
                    None
                }
            })
            .collect();

        Self { users }
    }
}

impl UserRepo for HtpasswdUserRepo {
    async fn insert(
        &self,
        _user: crate::users::User,
    ) -> Result<Option<crate::users::User>, crate::users::UserRepoError> {
        unimplemented!("HtpasswdUserRepo is readonly!")
    }

    async fn get(&self, user_id: &str) -> Result<crate::users::User, crate::users::UserRepoError> {
        self.users
            .get(user_id)
            .map(|u| User {
                id: u.to_owned(),
                name: u.to_owned(),
            })
            .ok_or(UserRepoError::NotFound(user_id.to_string()))
    }

    async fn remove(
        &self,
        _user_id: &str,
    ) -> Result<crate::users::User, crate::users::UserRepoError> {
        unimplemented!("HtpasswdUserRepo is readonly!")
    }
}
