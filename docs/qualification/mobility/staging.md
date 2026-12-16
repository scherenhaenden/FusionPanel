# Protected snapshot staging

The staging endpoint copies the contents of an offline, protected filesystem
snapshot into a separate protected directory. Both directories must be available
to the **same target agent process**. This mode does not provide network
transport, database transfer, routing changes, live cutover or source deletion.

The target agent reads `FUSIONPANEL_TRANSFER_INVENTORY` from its environment.
The file and all ancestors, and both roots and their ancestors, must be
canonical, root-owned and not group/world writable. Each inventory entry has
`tenant_id`, `site_id`, `node_id` and optional `snapshot_root` and
`staging_root`. Supply one source entry and one target entry for the same
tenant and site. Snapshot contents must also be root-owned and protected.
Symlinks, hard-linked files and special files are rejected. Limits are 10,000
entries, 32 directory levels and 1 GiB. Staging preserves file contents and
directory structure with private permissions; it does not preserve ownership,
ACLs, timestamps or executable bits.

An authorized site updater can POST to `/v1/mobility/staging/{site_id}` with
`transfer_id` and `target_node_id` UUIDs. The response is 202 with a
`job_id` and `cutover: false`. Poll the job for its outcome and log. Repeating
the same request returns the same job. To reconcile an interrupted copy, send
the same IDs with `recover: true` and a new `recovery_id` UUID. Reuse that
recovery ID for retries of the same request. The agent serializes attempts
using a persistent lock file and verifies the journal and source digest
before recovering. If the journal is missing or the snapshot changed, manual
investigation is required. Do not remove lock files while agents are running.

A successful job verifies staged file content only. Existing move/copy execution
remains unsupported until a real transport and cutover adapter is available.
