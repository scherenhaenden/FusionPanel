# Database backup API qualification

The hosted workflow starts disposable PostgreSQL, MariaDB and MinIO services,
then runs the real API and HTTP agent. It exercises local and S3 backup and
restore for both engines, verifies restored data and source preservation, and
checks tenant/node binding and idempotent replay. The database client bridges
execute clients in the workflow's service containers. The fixture refuses to
run outside GitHub-hosted Actions.

A system administrator first assigns the node to the tenant using
`POST /v1/nodes/{node_id}/tenant`, then asserts the physical location of a
ready database with `PUT /v1/databases/{id}/node-binding` and
`{"node_id":"..."}`. The binding is immutable. The operator must verify
the physical location before binding. Bindings do not discover or move data.

Create a database backup using `POST /v1/backups` with
`{"node_bound":true,"target":{"kind":"database","database_id":"..."},"destination":{...}}`.
Restore with `POST /v1/backups/{id}/restore` and
`{"target_database_id":"...","destination":{...}}`. The independent
destination database must be ready and bound to the same tenant, node and
engine. Both operations require an Idempotency-Key. The destination must be
provided again for S3. Archive checksum verification is required for bound
restores.

Unbound legacy operations remain available for unbound databases. Bound
database bundles and scheduled execution are not supported by this increment.
The fixture uses two node credentials on one hosted runner and does not prove
multi-host operation or disaster recovery.
