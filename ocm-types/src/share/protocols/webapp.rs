// SPDX-FileCopyrightText: 2026 Matthias Kraus <info@opengeomesh.org>
//
// SPDX-License-Identifier: LGPL-3.0-or-later

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use super::ProtocolRequirements;


#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct WebAppProperties {
    /// A URI to a client-browsable view of the Shared Resource, such
    /// that users MAY use a web application available at the Sending
    /// Server.  The URI MUST be absolute, including a hostname.  In
    /// case the underlying Resource is a folder, the URI MUST act as a
    /// root path, such that files located within the folder are made
    /// accessible in the web app by appending their relative path to
    /// the URI.
    pub uri: String,
    /// How the recipient SHOULD
    /// present the URI to the user.  The `targets` array MUST NOT be
    /// empty. 
    ///
    /// A Sending Server MUST NOT offer a target that the recipient did
    /// not advertise in its `webapp-receive` discovery property.
    #[serde(skip_serializing_if = "HashSet::is_empty", default)]
    pub targets: HashSet<WebAppTarget>, 
    /// The permissions granted to the sharee. MUST NOT be empty.
    pub permissions: Vec<WebAppPermissions>,
    /// The requirements that the sharee MUST fulfill to
    /// access the Resource.  The requirements MUST at least include
    /// `must-exchange-token`.  If multiple protocols are present in the
    /// share payload, the requirements for the different protocols MUST
    /// agree.  For example, if a webapp share is sent in the same payload
    /// as a webdav share, both protocols MUST carry the same
    /// requirements, and both requirement arrays MUST include
    /// `must-exchange-token`.
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub requirements: Vec<ProtocolRequirements>,
    /// A secret for accessing the remote web app.  To give access to the
    /// remote app, the receiver MUST first exchange this value at the
    /// Sending Server's "tokenEndPoint" using the Code Flow, then perform
    /// an HTTP POST request to the given `uri` with the resulting bearer
    /// token in a form field named `access_token`.  The shared secret MUST NOT
    /// be exposed to the browser and MUST NOT appear in any URI.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub shared_secret: Option<String>,
    /// A human-friendly name of the web application, to be used in user
    /// interfaces when referring to this Share.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub app_name: Option<String>,
    /// A string in the form of a media type (MIME type) that describes the
    /// share as a whole, primarily intended as a way for the receiving
    /// server to select an appropriate local icon for the share.  This is
    /// display metadata and MUST NOT be interpreted as fetchable or
    /// executable content.  It does not need to appear in `mediaTypes`, but
    /// SHOULD describe the primary shared resource. [RFC6838]
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub app_icon_hint: Option<String>,
    /// An array of media types (MIME types) the webapp server can handle.
    /// This can be any media type entries from the IANA Media Type
    /// registry.  The receiver MAY use this as a hint for UI or routing
    /// decisions, and MAY ignore values it does not understand.  Unlike
    /// `appIconHint`, this describes formats the webapp can open rather
    /// than the share-level icon hint. [RFC6838]
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub media_types: Vec<String>,
}


#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WebAppTarget {
    /// `blank` signals the recipient to open the URI in a top-level
    ///   browsing context chosen by the receiver, such as a new window or
    ///   tab, or a full page navigation in the current window.
    Blank,
    /// `iframe` signals the recipient to embed the URI in an iframe
    ///   within its own UI, when the Sending Server allows framing by
    ///   this receiver.
    Iframe
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WebAppPermissions {
    /// `view` allows access to the web app in view-only mode.
    View,
    /// `read` allows read-only access including download of a copy.
    Read,
    /// `write` allows create, update, and delete rights on the resource.
    Write,
    /// `share` allows re-sharing rights on the resource.
    Share,
}

