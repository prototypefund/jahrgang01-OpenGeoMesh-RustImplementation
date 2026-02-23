use serde::{Deserialize, Serialize};


#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DataTxProperties {
    /// An optional secret to be used to access the resource, such
    /// as
    /// a bearer token. If a `code` is provided, it SHOULD be used
    /// instead via the code flow interaction, and the `sharedSecret`
    /// SHOULD be omitted. To prevent leaking it in logs it MUST NOT
    /// appear in any URI.
    pub shared_secret: String,

    /// An URI to access the resource at the sending server. The
    /// URI
    /// SHOULD be relative, such as a key or a UUID, in which case the
    /// prefix exposed by the `/.well-known/ocm` endpoint SHOULD be used
    /// to access the resource, or it MAY be absolute, including
    /// a hostname. The latter is NOT recommended because of security
    /// concerns.
    pub src_uri: String,
    /// The size of the file to be transferred from the sending server.
    pub size: Option<u64>,
}

