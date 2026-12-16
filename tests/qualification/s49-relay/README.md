# Site snapshot relay

The relay transfers content to a protected staging directory through S3.
It does not change routing, site placement, or live files. It supports
regular single-link files and directories only, with a 32 MiB content
limit, 48 MiB packet limit, 10,000 entries, and bounded depth. File modes,
ownership, databases and runtime state are not preserved.

Each node needs its own protected root-owned transfer inventory and
`FUSIONPANEL_TRANSFER_RELAY_CONFIG` pointing to a root-owned 0600 JSON file.
The configuration is scoped to one tenant and site and contains
`tenant_id`, `site_id`, `endpoint`, `bucket`, `region`, `access_key`,
`secret_key`, and `signing_key_hex` (32 random bytes, hex encoded).
Provision the same site signing key to the two trusted nodes through the
operator's secret management process. Use site-scoped S3 credentials and
HTTPS outside loopback. Never put these credentials in API requests.
The source inventory needs a protected snapshot root and a separate staging
root for its export journal. The target needs a protected staging root.
The source snapshot must remain stable for retries using the same transfer ID.

Use `POST /v1/mobility/relay/{site_id}` with `transfer_id`,
`target_node_id`, and `phase` set to `export`. After the source job succeeds,
submit `phase: import` with its `export_job_id`. Use `phase: recover` with
the same export job ID after an interrupted import. A failed job may require
explicit job reconciliation before retry. A missing or corrupt journal
requires operator reconciliation. Revoked or foreign nodes cannot receive
new relay jobs. Existing local staging remains available.

The hosted test uses a real disposable MinIO service and independent local
roots, plus focused API authorization tests. It does not qualify separate
physical hosts, packet loss, live cutover, or routing rollback. S3 objects
and export journals require operator retention and cleanup.
