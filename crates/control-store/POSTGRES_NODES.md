# PostgreSQL node registry

The node registry is independently activated. Existing resource, job, and
other control-store repositories retain their own activation requirements.
Use a trusted SQLite backup and an empty or already initialized PostgreSQL
replica for the same source. Set `FUSIONPANEL_POSTGRES_DSN` in the environment.
For a private CA, pass `--ca-der PATH` before the subcommand.

    fusionpanel-control-replica --sqlite /path/to/control.sqlite snapshot
    fusionpanel-control-replica --sqlite /path/to/control.sqlite activate-nodes --confirm-node-cutover

The activation fences SQLite node writes and rebuilds the node registry from
the frozen source. A failure after the SQLite fence can leave PostgreSQL
inactive. Inspect both states and retry activation on the same source after
confirming PostgreSQL is inactive. Never remove the fence while PostgreSQL
may be active. A lost commit response requires operator verification.

Configure every API instance with `FUSIONPANEL_POSTGRES_NODES=1`,
`FUSIONPANEL_POSTGRES_DSN` and `FUSIONPANEL_POSTGRES_SOURCE_ID`.
Optionally set `FUSIONPANEL_POSTGRES_CA_DER` to a trusted DER CA file.
Startup verifies the source identity, fence definitions and active destination.
Without this configuration, a fenced source causes startup to fail.

Node registration accepts an optional tenant_id for a system administrator.
Tenant sessions can list and manage their own nodes with the corresponding
tenant permissions. Global nodes remain available to the system administrator.
Heartbeat requires the node credential and rechecks it when updating the
last-seen timestamp. Existing internal node consumers use the selected store.
Client reconfiguration is required at cutover. This does not qualify
multi-node failover or migrate other repositories.
