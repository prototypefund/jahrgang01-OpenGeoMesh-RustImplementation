<!--
SPDX-FileCopyrightText: 2026 Matthias Kraus <info@opengeomesh.org>

SPDX-License-Identifier: LGPL-3.0-or-later
-->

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

## Configuration

Configuration is set using ENV Variables

```ENV
    OCM_SERVER_URL = "https://demo.opengeomesh.org"        # URL for accessing this OCM Server
    OCM_ALLOW_HTTP = "false"    # Allow the usage of HTTP. This should only be allowed in testing setups.
    OCM_REQUIRE_SIGNATURES = "true" # Require incoming notifications to be signed. Not yet compatible with Nextcloud
    OGM_OGCAPI_RESOURCE_URI     # Address of the OGC API server providing sharable collections. Required when building with feature `ogcapi`
```

## Usage

```bash
# Create users in htpasswd file
htpasswd -B htpasswd test

# Start the OCM Server
cargo run --bin ocm-server-axum --features tracing,htpasswd-users
```


```bash
# Send a share
curl -X POST http://localhost:3000/api/sent-shares -u test -d '{"share_with":"matthias@localhost:3000", "resource": "Cargo.toml"}' -H "Content-Type: application/json"

# List sent shares
curl http://localhost:3000/api/sent-shares -u test
#Enter host password for user 'test':
#{"shares":[{"code":"asdf","name":"Cargo.toml","owner":"test@localhost:3000","ownerDisplayName":"test","protocol":{"name":"multi","webdav":{"permissions":["read"],"sharedSecret":"password","uri":"https://fqdn/some-webdav/workspace/prototype-fund/repos/OpenCloudMesh-rs/Cargo.toml"}},"providerId":"9485bbe7-724b-41e8-a4e2-c622e5a36376","resourceType":"file","sender":"test@localhost:3000","senderDisplayName":"test","shareType":"user","shareWith":"matthias@localhost:3000"}]}

# List received shares
curl http://localhost:3000/api/received-shares -u matthias
# Enter host password for user 'matthias':
# {"shares":[{"code":"asdf","name":"Cargo.toml","owner":"test@localhost:3000","ownerDisplayName":"test","protocol":{"name":"multi","webdav":{"permissions":["read"],"sharedSecret":"password","uri":"https://fqdn/some-webdav/workspace/prototype-fund/repos/OpenCloudMesh-rs/Cargo.toml"}},"providerId":"9485bbe7-724b-41e8-a4e2-c622e5a36376","resourceType":"file","sender":"test@localhost:3000","senderDisplayName":"test","shareType":"user","shareWith":"matthias@localhost:3000"}]}

# Delete sent share
curl -X DELETE -u test http://localhost:3000/api/sent-shares/9485bbe7-724b-41e8-a4e2-c622e5a36376

# List sent shares
curl http://localhost:3000/api/sent-shares -u test
Enter host password for user 'test':
{"shares":[]}

# List received shares
curl http://localhost:3000/api/received-shares -u matthias 
Enter host password for user 'matthias':
{"shares":[]}

```
