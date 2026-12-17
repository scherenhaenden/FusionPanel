# API and SQLite recovery qualification

The hosted fixture starts two real API processes against a disposable SQLite
file. It creates website records through the API under two fixture tenants,
cuts a loopback proxy connection, kills the primary, switches the proxy to the
secondary and verifies reads and a new write. A consistent SQLite online
backup is restored into a separate file after both original processes stop.
The fixture checks database integrity, tenant isolation, snapshot contents
and the expected loss of the post-snapshot write. A new write is verified
after restarting the restored API.

Tenant bootstrap records are seeded directly into the disposable database
because no public create-tenant route exists. Website records and jobs are
created through the real API. No agent provisions a live website.

This covers a process failure, a proxy-level connection cut and shared-file
SQLite recovery on one hosted runner. It does not qualify separate hosts,
replication, PostgreSQL, network routing or automatic failover. Recovery
uses the backup snapshot as the recovery point. The fixture removes only its
own temporary directory and processes.
