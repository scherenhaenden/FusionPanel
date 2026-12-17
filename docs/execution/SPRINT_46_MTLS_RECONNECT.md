# Sprint 46 mTLS reconnect acceptance

The hosted workflow starts the actual API router with the production mTLS
handshake, certificate binding and node-token authorization code. A real agent
worker uses its normal retry loop. The fixture kills the API, observes a worker
transport failure, starts a new API process against the same SQLite database,
and requires a later authenticated heartbeat from the original worker process.
It also rejects an unbound certificate signed by the fixture CA, an incorrect
bearer token and an incorrect server trust root.

Run `python3 -B tests/qualification/s46-mtls-reconnect.py` from a clean checkout
with Rust, Cargo, Python 3 and OpenSSL. The script builds only the API and agent
test binaries. It generates short-lived fixture certificates in a private
temporary directory, binds loopback and cleans up its own child processes and
files. The hosted job limits Cargo to two jobs and removes its build directory.

Production certificate and inventory loaders still require protected root-owned
files. Only the test server and test worker supply fixture bytes directly. The
fixture does not exercise production file ownership, WireGuard, host routing,
remote nodes, certificate rotation or a multi-node deployment.
