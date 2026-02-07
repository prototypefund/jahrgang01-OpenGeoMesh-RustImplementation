// SPDX-FileCopyrightText: 2026 Matthias Kraus <info@opengeomesh.org>
//
// SPDX-License-Identifier: LGPL-3.0-or-later

#[cfg(feature = "htpasswd-users")]
/// Get users from a htpasswd file.
pub mod htpasswd;
#[cfg(feature = "unix-users")]
/// Get users from unix users.
pub mod unix;

/// Re-Export of the user traits from opencloudmesh.
pub(crate) use opencloudmesh::drivers::users::*;
