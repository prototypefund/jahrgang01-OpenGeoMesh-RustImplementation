/// Mange sent and received shares on this instance 
pub mod shares;
/// Provide access to users on this instance.
pub mod users;
/// Provide access to sharable resources on this instance.
pub mod resources;

#[cfg(feature = "unix-users")]
/// Get users from unix users.
pub mod unix_users;
#[cfg(feature = "htpasswd-users")]
/// Get users from a htpasswd file.
pub mod htpasswd_users;
