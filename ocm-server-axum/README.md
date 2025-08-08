# OCM Server Axum

OCM Service implementation based on [axum](https://crates.io/crates/axum).
This can be integrated into axum based services to add support for resource sharing via 
OpenCloudMesh.

## Status

This is currently in heavy development and not yet production ready.

## Features

* `tracing` Enable tracing
* `unix-users` Get OCM users from unix users. This currently does not support 
authentication for user API.
* `htpasswd-users` Get OCM users from a 
[htpasswd](https://httpd.apache.org/docs/current/programs/htpasswd.html) file.
Supports all Hashes supported by 
[htpasswd-verify](https://crates.io/crates/htpasswd-verify) and can authenticate access
to the user API via Basic Auth.
