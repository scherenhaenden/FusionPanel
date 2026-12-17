# Mesh enrollment

The optional mesh listener is separate from the loopback web listener. Set
`FUSIONPANEL_MESH_LISTEN` to a specific local IP and port. Configure
`FUSIONPANEL_MESH_CA`, `FUSIONPANEL_MESH_SERVER_CERT`,
`FUSIONPANEL_MESH_SERVER_KEY`, and `FUSIONPANEL_MESH_ENROLLMENTS` as
absolute canonical paths. Files and their ancestors must be root-owned and
not writable by group or others. Private keys and enrollment inventory must
have no group/other permission bits. Provision service access through an
appropriate protected credential mechanism.

The enrollment inventory is a JSON array containing `node_id`,
`certificate_sha256` (SHA-256 of the DER leaf certificate), and
`token_sha256` (SHA-256 of the existing registered node bearer token).
Keep token material out of shell history and logs. Each certificate and token
must be unique. The listener accepts only node heartbeat, metrics and job
endpoints, and requires both the enrolled certificate and matching bearer
token. Rotate the inventory and restart the API when rotating credentials.
The ordinary loopback HTTP listener remains separate.

Provision an agent with its registered node ID/token and HTTPS mesh URL.
Set `FUSIONPANEL_MESH_CA`, `FUSIONPANEL_MESH_CLIENT_CERT` and
`FUSIONPANEL_MESH_CLIENT_KEY`. The client verifies the server against only
the configured CA and checks its hostname. The server certificate must
cover the hostname used in the URL, and the client certificate must be
valid for client authentication. Partial settings fail closed.

WireGuard enrollment requires an existing dedicated interface named with
the `fpwg` prefix and a pre-provisioned route to the peer address. Run
`fusionpanel-agent --enroll-wireguard /absolute/protected/inventory.json`
only during an authorized operator maintenance window. The root-owned,
mode-0600 inventory contains `interface`, `peer_public_key`,
`peer_endpoint` (IP:port), and `peer_ip` (single IPv4 or IPv6 address).
The command refuses existing peers and overlapping allowed IPs. It changes
runtime state only. Persist the desired configuration through the host's
trusted WireGuard provisioning system and verify an actual handshake and
mTLS request from the enrolled node. No private WireGuard key is accepted.
