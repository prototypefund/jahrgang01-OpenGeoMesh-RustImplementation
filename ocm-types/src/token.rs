// SPDX-FileCopyrightText: 2026 Matthias Kraus <info@opengeomesh.org>
//
// SPDX-License-Identifier: LGPL-3.0-or-later

use serde::{Deserialize, Serialize};


#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
struct TokenRequest{

    /// FQDN of the Receiving Server.
    /// example: receiver.org
    client_id: String,
    /// Code received in the Share Creation Notification
    /// example: xyz
    code: String,
    /// Must be set to 'ocm_authorization_code'
    /// example: ocm_authorization_code
    grant_type: GrantType, 
}

#[derive(Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
enum GrantType {
    #[default]
    OcmAuthorizationCode
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
struct TokenResponse{
    /// The bearer token to be used to access the protocol-specific API(s)
    /// example: asdfgh
    access_token: String,
    /// Must be set to 'bearer'
    /// example: bearer
    token_type: TokenType,
    /// Number of seconds before this access_token will need to be refreshed.
    /// example: 3600
    expires_in: i64,
    /// A refresh token
    /// example: qwertyuiop
    refresh_token: String
}

#[derive(Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
enum TokenType {
    #[default]
    Bearer
}
