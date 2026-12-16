# Node HTTP identity acceptance

The hosted fixture starts the real API with a temporary SQLite database and
loopback listener. It registers two identities, verifies each bearer token
against its own and the other identity, revokes one, checks its heartbeat and
job claim are rejected, and verifies the other remains usable. It also checks
that a revoked name cannot re-enroll and that listing does not expose tokens.

Run `cargo build --locked -p fusionpanel-api` followed by
`python3 tests/qualification/sprint50/nodes_http.py /absolute/path/to/fusionpanel-api`.
The fixture terminates the child and removes its temporary database on exit.

The signed driver additionally exercises the real signed-heartbeat endpoint
with two identities, invalid signatures, expired timestamps, replay, and a
valid signature after revocation. The hosted workflow also starts the real
agent worker and checks that its signed heartbeat reaches SQLite.

The heartbeat uses the existing node bearer token as an HMAC-SHA256 key.
The server checks the current credential, a 60-second timestamp window,
and a one-use nonce stored in SQLite. TLS is required outside loopback.
The legacy bearer heartbeat and other API routes remain available for
compatibility. Signed job claims, logs, metrics and a general signed RPC
protocol remain outside this fixture's scope and require further work
under issue #37.

Set `FUSIONPANEL_NODES_API_BINARY` to the absolute API executable path and
set `FUSIONPANEL_NODES_{INTEGRATION,E2E}_DRIVER` to the absolute path of
`nodes_signed_driver.py` when running the standalone node gates.
