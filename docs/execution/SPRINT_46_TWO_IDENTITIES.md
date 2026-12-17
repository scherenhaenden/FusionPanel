# Sprint 46 two-identity mTLS qualification

The hosted qualification starts the real operator API and mTLS listener against
one temporary SQLite store. It registers two nodes through the operator API,
binds distinct client certificates and returned token hashes to their IDs, and
runs two real agent workers against the production mesh listener. It requires
both heartbeats, rejects cross-identity credentials, an incorrect token, an
unenrolled certificate and an incorrect trust root, then revokes one node
through the operator API. The revoked worker must exit with an authorization
error while the other continues heartbeating. Re-enrollment of the revoked
name must fail.

Run `python3 -B tests/qualification/s46-two-identities.py` with Rust, Cargo,
Python 3 and OpenSSL. The fixture generates temporary certificates, binds only
loopback and cleans up its own child processes and temporary files. Hosted CI
limits Cargo to two jobs and removes its dedicated build directory.

Only test-only entry points accept certificate bytes directly. Production
file ownership and permission checks remain unchanged. This demonstrates
mutual TLS and bearer-token binding, with authentication in the TLS handshake
and per-request token checking. It does not demonstrate per-request digital
signatures, certificate revocation lists, WireGuard, remote deployment,
PostgreSQL failover or the Sprint 50 standalone qualification gates.
