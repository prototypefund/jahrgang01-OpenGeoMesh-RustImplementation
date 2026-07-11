<!--
SPDX-FileCopyrightText: 2026 Matthias Kraus <info@opengeomesh.org>

SPDX-License-Identifier: LGPL-3.0-or-later
-->

# OpenCloudMesh

This is a modular Rust implementation of the [OpenCloudMesh 1.3.0](https://github.com/cs3org/OCM-API/blob/v1.3.0/IETF-RFC.md) protocol.

> Open Cloud Mesh is a server federation protocol that is used to notify a Receiving Party that they have been granted access to some Resource. It has similarities with authorization flows such as OAuth, as well as with social internet protocols such as ActivityPub and email.
>
> Open Cloud Mesh only handles the necessary interactions up to the point where the Receiving Party is informed that they were granted access to the Resource. The actual resource access is then left to protocols such as WebDAV and others.

This crate is based on the types implemented in [ocm-types](../ocm-types) and can be combined with 
[ocm-drivers](../ocm-drivers) to provide persistence.

See [ocm-server-axum](../ocm-server-axum) for an implementation of a service including OpenCloudMesh support.

## Supported API Flows
equest a user of an
  OCM server to share a resource.
| Flow | Description | State |
| --- | --- | --- |
| Discover | Get properties and capabilites offered by an OCM instance.  | ✓ |
| Share | Send and receive shares. | ✓ |
| Notifications | Inform sending or receiving instances about changes to shares. | ✓ |
| Invite Flow | Establish contact between instances based on invites |⏳ |
| Request Share | Request a user of an OCM server to share a resource. |⏳ |
