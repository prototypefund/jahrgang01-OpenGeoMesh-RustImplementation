// SPDX-FileCopyrightText: 2026 Matthias Kraus <info@opengeomesh.org>
//
// SPDX-License-Identifier: LGPL-3.0-or-later

mod ocm;

/// Provide properties and capabilities offered by an OCM server.
pub use ocm::discovery;

/// Optional Notifications can used to inform the other party about a change
// that concerns a previously known entity, such as a Share or a trusted User.
// See [Share Acceptance Notification](https://github.com/cs3org/OCM-API/blob/develop/IETF-RFC.md#share-acceptance-notification)
// for more details.
pub use ocm::notifications;

/// Notify a Receiving Server that a new Share has been created.
/// See [Share Creation Notification](https://github.com/cs3org/OCM-API/blob/develop/IETF-RFC.md#share-creation-notification)
/// for more details.
pub use ocm::shares;

pub use ocm::setup_ocm_router;

pub mod http_client;
pub mod http_signatures;

#[cfg(feature = "htpasswd-users")]
pub mod auth;

// Re-Export driver traits so users of this lib don't need to directly depend on the opencloudmesh crate
// when implementing their own drivers
pub use opencloudmesh::drivers;
pub use ocm_types as types;
pub use opencloudmesh::discovery::discover;
pub use opencloudmesh::share;
pub use opencloudmesh::share::send_share;
