# PostgreSQL job queue cutover

The default job queue remains SQLite. PostgreSQL is opt-in and requires
certificate-verified TLS. The job database must be dedicated to this queue.
Other panel repositories, including node identity and authorization, remain
SQLite-backed.

## Offline cutover

1. Back up the SQLite database and stop every API and other SQLite job writer.
2. Provision an empty PostgreSQL database and a trusted TLS certificate.
3. Set `FP_JOBS_PG_DSN` and, for a private CA, `FP_JOBS_PG_CA_DER` in the
   migration process environment. Keep credentials out of command history.
4. Run `fusionpanel-jobs-migrate --sqlite PATH --confirm-offline-cutover`.
5. Set `FUSIONPANEL_JOB_POSTGRES_DSN` and optionally
   `FUSIONPANEL_JOB_POSTGRES_CA_DER` for every API instance, then start them.

Startup verifies the migration identity, source fences and destination state.
A partial configuration or mismatched source fails startup. The source remains
fenced after cutover. If migration reports an ambiguous failure, inspect both
backends before retrying and follow [the recovery notes](../../crates/jobs/POSTGRES.md).
This procedure requires downtime for job writers.

API instances may claim jobs concurrently. New agents send claim epochs with
logs and completion requests. Deploy the API update before the new agent when
using an older API that rejects additional log fields. PostgreSQL mode rejects
requests without an epoch. SQLite mode continues to accept legacy requests.

This cutover does not provide complete panel HA or automatic reverse migration.
