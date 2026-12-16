# PostgreSQL identity store

`PostgresIdentityStore` is a standalone, opt-in implementation. The API still uses SQLite. This increment does not establish full control-plane HA.

## Cutover

1. Stop all identity writers and take a verified SQLite backup. Provision a dedicated PostgreSQL database and credentials. Protect both the DSN and CA material from logs and command history.
2. From a blocking thread, call `connect_with_ca` with the DSN and any additional trusted DER CA certificates. TLS certificate and hostname verification are required. The store starts inactive.
3. Call `migrate_quiesced_sqlite` with the source store. It copies the identity tables, commits a persistent SQLite write fence, then activates PostgreSQL. It requires an empty, inactive destination. It does not start or switch the API.
4. Call `verify_fenced_source` on each new store instance with the original SQLite source. This checks the source UUID, all 12 trigger definitions and the active destination identity. Operations fail closed until verification succeeds. Integrators must keep the original source available for verification.
5. Only after successful verification should an independently reviewed integration route identity operations to the new store. Keep the fenced source and backup for recovery.

## Failure and recovery

A failure before the SQLite fence commits rolls back the copy and fence. If PostgreSQL activation fails or its commit result is ambiguous after the fence commits, SQLite stays fenced. Stop writers and inspect the destination state and source fence before taking action. If PostgreSQL is active and its source ID matches, verify the fence and continue. If it is inactive and empty, the quiesced migration can be retried. Any other state requires operator investigation and a verified backup. No automatic unfencing or rollback is provided. Never resume writes to both stores.

Operations are serialized with a PostgreSQL row lock to order authentication and revocation. This limits throughput. The synchronous client must run on blocking threads or a Tokio multithread runtime; current-thread runtimes fail closed. Session saves are insert-only so a revoked session cannot be resurrected by replacement. PostgreSQL errors are deliberately redacted.

## Qualification

The hosted `s46-postgres-identity.yml` workflow uses a disposable, unprivileged PostgreSQL instance with TLS and ephemeral credentials. It covers migration, source fencing, tenant-scoped roles, sessions and revocation, TLS rejection, and interrupted activation. No production service is contacted. SQLite remains the default until API integration and a separately qualified operational cutover exist.
