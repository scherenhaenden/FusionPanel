# Node HTTP identity acceptance

The hosted fixture starts the real API with a temporary SQLite database and
loopback listener. It registers two identities, verifies each bearer token
against its own and the other identity, revokes one, checks its heartbeat and
job claim are rejected, and verifies the other remains usable. It also checks
that a revoked name cannot re-enroll and that listing does not expose tokens.

Run `cargo build --locked -p fusionpanel-api` followed by
`python3 tests/qualification/sprint50/nodes_http.py /absolute/path/to/fusionpanel-api`.
The fixture terminates the child and removes its temporary database on exit.

This is HTTP bearer authentication evidence. It does not qualify the signed
node RPC scenarios in `modules/nodes/tests/{integration,e2e}.rs`. The current
node API authenticates bearer tokens and has no signed node RPC verifier.
Those gates remain blocked pending the runtime and protocol integration
tracked in issue #37.
