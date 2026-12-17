# PostgreSQL job queue

`PostgresJobStore::connect_with_ca` requires certificate-verified TLS.
Connections initialize an inactive schema. Call `activate_empty` only for a
new empty deployment. For an existing queue, stop all SQLite writers, call
`migrate_quiesced_sqlite`, and switch all API instances to PostgreSQL only
after success. The source data remains intact for inspection. The SQLite
transaction installs persistent triggers rejecting INSERT, UPDATE and DELETE
on jobs and logs before the PostgreSQL activation commits. This is an offline
cutover and does not replicate subsequent writes.

A failure before the SQLite commit rolls back the fence and the PostgreSQL
transaction. A failure after that commit leaves SQLite fenced. Check the
destination's fp_job_backend.active flag and copied data using a trusted
administrative connection before recovery. If PostgreSQL is active, use it;
if it is inactive and empty, retry migration. A lost commit response can be
ambiguous. Never remove the SQLite triggers or resume source writers until
destination state is verified. Recovery to SQLite after PostgreSQL writes
requires a separately quiesced reverse migration. These triggers protect
ordinary SQL writes, not administrators with permission to alter the schema.

Independent store instances claim with PostgreSQL `FOR UPDATE SKIP LOCKED`.
Completion and log append require the exact claim epoch and worker ID. Calls
are synchronous and must run on blocking workers in an async application.
The API still uses SQLite until explicitly integrated. Its log request must
carry the claim epoch before enabling the PostgreSQL backend. SQLite fallback
after activation requires a separate quiesced reverse migration.

The hosted test starts a private, unprivileged TLS PostgreSQL instance and
covers migration, concurrent claims and idempotency, stale epochs, log limits,
and reconnect persistence. It does not qualify multi-node API failover.

## Offline migration command

Stop every API, agent, and other process that can write the SQLite queue.
Take a verified backup and prepare an empty PostgreSQL database. Set
`FP_JOBS_PG_DSN` in the process environment and optionally
`FP_JOBS_PG_CA_DER` to the path of a private CA certificate in DER format.
Do not place credentials in shell history or command arguments. Run

```sh
fusionpanel-jobs-migrate --sqlite /path/to/jobs.sqlite --confirm-offline-cutover
```

The command installs the source fence and verifies the destination's
migration identity. Start the integrated PostgreSQL writers only after
success. `verify_fenced_source` checks the active destination, the source
identity and the definitions of all six SQLite triggers. A copied database
retains its identity, so protect backups and source files from unauthorized
access. Schema administrators can remove triggers and are outside this fence.

## Online copy and final cutover

For a source already using SQLite WAL mode, run

```sh
fusionpanel-jobs-migrate --sqlite /path/to/jobs.sqlite --confirm-online-cutover
```

The command installs transactional change-capture triggers, copies a consistent
read snapshot while source writers continue, then takes a SQLite write lock to
reconcile changed jobs and their logs. It installs the same persistent source
fence before activating PostgreSQL. Writers to SQLite must reconnect to the
integrated PostgreSQL API after cutover. The command does not switch clients
or guarantee uninterrupted requests during the final lock and reconnection.
The final lock duration depends on the number of changed jobs and logs.

WAL mode must be configured and verified separately. Capture history is
retained for diagnosis and can grow during failed attempts. A failure before
the final SQLite commit leaves source writes enabled and capture installed.
Retry after resolving the failure. If the SQLite fence committed, follow the
cross-backend recovery procedure above and verify PostgreSQL activation before
any action. Capture triggers are removed atomically with the final fence.

### Recovery after an interrupted final commit

There is no atomic transaction spanning SQLite and PostgreSQL. If the SQLite
fence committed and the PostgreSQL commit failed or its response was lost,
keep SQLite writers stopped. Inspect `fp_job_backend.active` and
`migration_source` on PostgreSQL, the destination job/log counts, and
`fp_job_migration_source.source_id` on SQLite using trusted administrative
connections. If active, verify the identity and six triggers with
`verify_fenced_source` and use PostgreSQL. If inactive and empty, retry the
migration against the same source. If the state is inconsistent or uncertain,
stop and investigate using backups. Do not remove the fence or write to both
backends. Recovery is an operator procedure. The hosted contract injects a
failure after the SQLite commit and verifies the inactive destination, intact
source data, rejected source writes, and successful retry on a new connection.
