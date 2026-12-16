# Reversible static-site activation

The hosted fixture starts the real API and two HTTP agents, an isolated MinIO
service and a loopback HTTP server in a disposable container. It seeds an
existing site and placement in SQLite, exports/imports snapshots through the
real relay, checks foreign-tenant rejection and idempotency, forces an HTTP
probe failure, and verifies that the old link and content return. It then
activates and explicitly rolls back a successful transfer. The source content
and placement are checked after both operations.

The operator must configure `FUSIONPANEL_TRANSFER_CUTOVER_CONFIG` on the
target, in a root-owned, non-group/world-accessible file under protected
canonical directories. It contains `tenant_id`, `site_id`, `node_id`,
`static_only: true`, `live_link` (an existing absolute symlink),
`release_root` (an existing independent protected directory), `probe_url`
(a numeric loopback HTTP URL without credentials, redirects or query), and
`probe_file` (a relative file within the static tree). The site must also
appear in the protected transfer inventory. Only root-owned regular files and
directories are supported. The probe must return the exact bytes of the
configured file. A protected release journal records the previous link before
switching it. Failed activation attempts restore and probe the previous link.
If recovery fails, inspect the protected journal and link before retrying.

Use `POST /v1/mobility/cutover/{site_id}` with `transfer_id`,
`target_node_id`, `import_job_id`, a unique `operation_id`, and `action`
of `activate` or `rollback`. A completed matching import and tenant-scoped
site update permission are required. Reuse an operation ID only for the same
request. A rolled-back transfer cannot be activated again. Only one active
release per configured site is supported until it is rolled back.

This changes a local static document-root symlink only. It does not update
public routing, DNS, control-plane placement, databases, processes, or
external clients. The fixture uses two agent processes in one network
namespace and a simulated HTTP failure, so it does not qualify separate
physical hosts, network partition, public cutover, or dynamic applications.
