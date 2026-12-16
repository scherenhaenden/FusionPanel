# PostgreSQL billing ledger

This standalone crate persists billing plans, subscriptions, usage, invoices,
authenticated payment events and audit records in PostgreSQL. Writes serialize
per tenant using transaction-scoped advisory locks. The schema is installed
explicitly with a migration role. It uses integer minor currency units.

## Integration boundary

Construct `BillingPostgres` with a caller-owned `postgres::Client` using
certificate-verified TLS. The crate does not configure credentials, create
connections, or authorize callers. Keep the synchronous client off async
request executor threads and use a bounded connection pool. Restrict direct
table writes to this repository and migration tooling because its advisory
locks protect period closure and idempotency.

The reseller table is a billing-owned projection. Provision it with trusted
tenant/reseller identities and quota counters, then keep counters current via
`update_reseller_usage`. The control plane must consume and enforce
`reseller_billing_status` before billing suspension is effective. This crate
does not synchronize SQLite resellers, migrate existing records, switch API
handlers, or provide distributed transactions with SQLite. Do not enable it as
an authoritative billing backend until ownership, migration, suspension
enforcement and recovery are integrated. Payment event authentication remains
the caller's responsibility.

## Qualification

The hosted test uses a disposable loopback PostgreSQL service and synthetic
credentials. It covers concurrent duplicate events, tenant isolation, invoice
closure, payment replay, suspension guards and reopening. Its plaintext
connection is confined to the test fixture. It does not qualify TLS,
replication/failover, migrations of existing data, production pooling or the
HTTP lifecycle.
