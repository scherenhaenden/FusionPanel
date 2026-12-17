# PostgreSQL billing and reseller directory

The standalone repository persists the reseller directory, billing plans,
subscriptions, usage, invoices, authenticated payment events and audit records.
Writes serialize per tenant using transaction-scoped advisory locks. Reseller
status is effective only when both administrative status and billing status
allow it. Billing cannot clear an administrative suspension.

## Integration boundary

Construct `BillingPostgres` with a caller-owned `postgres::Client` using
certificate-verified TLS. Keep synchronous work off async executor threads and
use a bounded pool. Authorization and payment signature verification remain
caller responsibilities. Restrict direct table writes to the repository and
migration role. All billing routes, webhook, scheduler, and reseller CRUD and
quota checks must use the selected backend together. Do not enable HTTP
activation until that hook is integrated and qualified.

## Offline cutover

Stop **all** legacy API and worker processes first. Back up the source and verify
the intended empty PostgreSQL destination and its TLS identity. The offline
operator calls `migration::migrate_offline(&mut client, source_path)` with a
verified connection. The operation installs a durable SQLite write fence for
resellers and billing, takes a bounded snapshot, imports all rows in a single
PostgreSQL transaction, commits the SQLite marker, and activates PostgreSQL.
It refuses a conflicting or nonempty destination. Repeating with the same
source and destination resumes after interruption. A failure after preparation
leaves SQLite fenced. Investigate before retrying. There is deliberately no
automatic unfence or fallback to SQLite.

Legacy suspensions are preserved as administrative suspensions because
historical ownership can be ambiguous. After billing is resolved, an authorized
operator can explicitly reactivate the reseller. The migration limits the
snapshot to 100,000 rows and 64 MiB of source values. Larger installations need
a separately qualified streaming migration.

Startup must call `legacy_is_fenced` before using SQLite and refuse the legacy
backend if true. Old binaries do not know this guard. Keep them stopped and
prevent deployment of old versions after cutover. The fence prevents writes
through normal SQL, and does not prevent stale reads by an old binary or
privileged removal of triggers. Recovery requires an operator-controlled
restore and reconciliation of any PostgreSQL writes since cutover.

## Qualification

The hosted test uses a disposable loopback PostgreSQL service and synthetic
credentials. It covers populated migration, retry and SQLite fencing, concurrent
duplicate events, tenant isolation, invoice closure, payment replay, suspension
and reopening. Its plaintext connection is confined to the test fixture. It
does not qualify production TLS, replication/failover, pooling, HTTP routing,
or operational cutover.
