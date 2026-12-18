# `fusionpanel-cli` Reference

`fusionpanel-cli` is the official operator and automation CLI for the FusionPanel control plane. It provides 32 top-level command groups covering core infrastructure, applications, fleet management, Edge Cloud, Managed PaaS, AI/FinOps, mesh/security, governance/release gates, and raw `/v1/*` API access.

## Global Options & Authentication

All global options may be passed before (or, where marked `global`, after) the subcommand:

| Flag / Env Var | Default | Description |
| :--- | :--- | :--- |
| `--server <URL>` | `http://127.0.0.1:8080` | Control-plane API base URL (`http://` or `https://`). |
| `--json` | `false` | Emit compact single-line JSON instead of human-readable or pretty-printed output. |
| `--tenant <ID>` / `--tenant-id <ID>` | `FUSIONPANEL_TENANT_ID` | Tenant UUID sent as `X-FusionPanel-Tenant-ID`. |
| `--idempotency-key <KEY>` | — | Idempotency key sent as `Idempotency-Key` for safe retries on mutating requests. |
| `FUSIONPANEL_TOKEN` | — | Bearer token used for all authenticated API commands (not required for `health` or `bootstrap`). |

### Request Body Convention (`--body`)

- **Modular commands** (`containers`, `deployments`, `wordpress`, `databases`, `dns`, `mail`, `nodes`, `jobs`, `files`, `cron`, `security`, `observability`, `admin`, `edge-cloud`, `managed-paas`, `ai`, `finops`, `mesh`, `fleet-security`, `governance`, `release-gates`, `api`): `--body` accepts either an inline JSON string (`'{"name":"app"}'`) or `@<file_path>` (`@payload.json`, up to 4 MiB).
- **Operator file commands** (`sites`, `backups`, `ha`, `migrations`, `ga-drill`): `--body` takes a local JSON file path or `-` for `stdin` (up to 1 MiB, must be a JSON object), keeping credentials out of shell arguments.

```bash
export FUSIONPANEL_TOKEN="fp_tok_..."
export FUSIONPANEL_TENANT_ID="00000000-0000-4000-8000-000000000001"
fusionpanel-cli --server https://panel.example.com --json health
```

---

## Top-Level Commands (32)

### 1. `health`
Check control-plane API health (`GET /v1/health`, unauthenticated).

```bash
fusionpanel-cli health
fusionpanel-cli --json health
```

### 2. `capabilities`
List enabled control-plane capabilities (`GET /v1/capabilities`).

```bash
fusionpanel-cli capabilities
```

### 3. `bootstrap`
Initialize local database state directly (no running API server required).

- `bootstrap operator [--database-url <PATH>] [--username <NAME>] [--password <PASS>]`
  - `--database-url`: SQLite path (env `FUSIONPANEL_DATABASE_URL`, default `./fusionpanel.db`).
  - `--username`: Initial operator username (default `admin`).
  - `--password`: Optional password; generates a random 16-character alphanumeric password if omitted.

```bash
fusionpanel-cli bootstrap operator \
  --database-url /var/lib/fusionpanel/fusionpanel.db \
  --username admin
```

### 4. `api`
Execute a raw authenticated HTTP call against any `/v1/*` control-plane route.

- `api <METHOD> <PATH> [--body <JSON|@FILE>]`
  - `METHOD`: `get`, `post`, `put`, `delete`, `patch` (case-insensitive).
  - `PATH`: Must start with `/v1/` and contain no traversal segments.

```bash
fusionpanel-cli api GET /v1/nodes
fusionpanel-cli --idempotency-key req-101 api POST /v1/websites --body @site.json
```

### 5. `sites`
Manage websites (`/v1/websites*`).

- `sites list`
- `sites get <UUID>`
- `sites create --body <FILE|->`
- `sites delete <UUID>`

```bash
fusionpanel-cli sites list
fusionpanel-cli sites create --body site.json
```

### 6. `backups`
Manage backups and restores (`/v1/backups*`).

- `backups list`
- `backups get <UUID>`
- `backups create --body <FILE|->`
- `backups restore <UUID> [--body <FILE|->]`

```bash
fusionpanel-cli backups create --body backup.json
fusionpanel-cli backups restore 11111111-1111-4111-8111-111111111111
```

### 7. `ha`
Manage high-availability control-plane peers and failover (`/v1/ha/*`).

- `ha peers`
- `ha upsert-peer --body <FILE|->`
- `ha heartbeat <UUID> [--healthy <true|false>]` (default `true`)
- `ha failover --body <FILE|->`

```bash
fusionpanel-cli ha peers
fusionpanel-cli ha heartbeat 22222222-2222-4222-8222-222222222222 --healthy true
```

### 8. `migrations`
Manage site/workload migrations (`/v1/migrations*`).

- `migrations list`
- `migrations create --body <FILE|->`
- `migrations approve <UUID> --revision <N>`
- `migrations stage <UUID> --revision <N> --source-archive <PATH>`
- `migrations cutover <UUID> --revision <N>`
- `migrations rollback <UUID> --revision <N>`

```bash
fusionpanel-cli migrations approve 33333333-3333-4333-8333-333333333333 --revision 1
```

### 9. `containers`
Manage containers and the curated container catalog.

- `containers list`
- `containers catalog`
- `containers deploy --body <JSON|@FILE>`
- `containers start <ID>`
- `containers stop <ID>`
- `containers restart <ID>`
- `containers delete <ID>`

```bash
fusionpanel-cli containers catalog
fusionpanel-cli containers deploy --body '{"template":"nginx","name":"edge-web"}'
```

### 10. `deployments`
Manage CI/CD Git targets, webhooks, builds, and promotions.

- `deployments list-targets`
- `deployments create-target --body <JSON|@FILE>`
- `deployments bind-webhook <ID> --body <JSON|@FILE>`
- `deployments trigger-build <ID> --body <JSON|@FILE>`
- `deployments list-builds [--target-id <ID>]`
- `deployments promote <ID> --body <JSON|@FILE>`
- `deployments rollback <ID> [--body <JSON|@FILE>]`

```bash
fusionpanel-cli deployments list-builds --target-id tgt_123
```

### 11. `wordpress`
Manage WordPress instances and fleet status.

- `wordpress list`
- `wordpress install --body <JSON|@FILE>`
- `wordpress update <ID> --body <JSON|@FILE>`
- `wordpress delete <ID>`
- `wordpress fleet-status`

```bash
fusionpanel-cli wordpress fleet-status
```

### 12. `databases`
Manage PostgreSQL and MariaDB databases (`/v1/databases*`).

- `databases list`
- `databases create [--body <JSON|@FILE> | --name <NAME> --engine <postgresql|mariadb>]`
- `databases get <UUID>`
- `databases delete <UUID>`
- `databases query <UUID> [--query <SQL> | --body <JSON|@FILE>]` (read-only SQL query)

```bash
fusionpanel-cli databases create --name appdb --engine postgresql
fusionpanel-cli databases query 44444444-4444-4444-8444-444444444444 --query "SELECT 1"
```

### 13. `dns`
Manage DNS zones, records, and DNSSEC (`/v1/dns/*`).

- `dns list-zones`
- `dns create-zone [--body <JSON|@FILE> | --domain <DOMAIN> [--default-ttl <SECS>]]`
- `dns delete-zone <UUID>`
- `dns list-records <ZONE_UUID>`
- `dns upsert-record <ZONE_UUID> [--record-id <RECORD_UUID>] --body <JSON|@FILE>`
- `dns dnssec-status <ZONE_UUID>`

```bash
fusionpanel-cli dns create-zone --domain example.com --default-ttl 300
```

### 14. `mail`
Manage mail domains, mailboxes, and DKIM (`/v1/mail/*`).

- `mail list-domains`
- `mail create-domain --body <JSON|@FILE>`
- `mail delete-domain <UUID>`
- `mail list-accounts <DOMAIN_UUID>`
- `mail create-account <DOMAIN_UUID> --body <JSON|@FILE>`
- `mail dkim <DOMAIN_UUID> [--body <JSON|@FILE>]` (omit `--body` to GET, provide `--body` to POST/rotate)

```bash
fusionpanel-cli mail dkim 55555555-5555-4555-8555-555555555555
```

### 15. `nodes`
Manage registered agent nodes (`/v1/nodes*`).

- `nodes list`
- `nodes register [--name <NAME>] [--scope <SCOPE>] [--tenant-id <UUID>] [--body <JSON|@FILE>]`
- `nodes get <UUID>`
- `nodes assign-tenant <UUID> [--tenant-id <UUID>] [--body <JSON|@FILE>]`
- `nodes capabilities <UUID> [--eligible <true|false>] [--scope <SCOPE>] [--body <JSON|@FILE>]`
- `nodes delete <UUID>`

```bash
fusionpanel-cli nodes register --name edge-node-1 --scope general
```

### 16. `jobs`
Manage asynchronous node jobs (`/v1/jobs*`).

- `jobs list`
- `jobs get <ID>`
- `jobs run [--operation <OP>] [--payload <JSON|@FILE>] [--body <JSON|@FILE>]`
- `jobs logs <ID>`
- `jobs cancel <ID> [--body <JSON|@FILE>]`

```bash
fusionpanel-cli jobs run --operation system.info --payload '{}'
```

### 17. `files`
Manage static website files (`/v1/websites/{site_id}/files*`).

- `files list <SITE_UUID> [--path <REL_PATH>]`
- `files read <SITE_UUID> --path <REL_PATH>`
- `files write <SITE_UUID> [--path <REL_PATH>] [--content <TEXT>] [--body <JSON|@FILE>]`
- `files delete <SITE_UUID> --path <REL_PATH>`

```bash
fusionpanel-cli files list 66666666-6666-4666-8666-666666666666 --path public
```

### 18. `cron`
Manage scheduled cron jobs (`/v1/cron*`).

- `cron list`
- `cron create [--name <NAME>] [--schedule <EXPR>] [--command <CMD>] [--enabled <true|false>] [--body <JSON|@FILE>]`
- `cron update <UUID> [--name <NAME>] [--schedule <EXPR>] [--command <CMD>] [--enabled <true|false>] [--body <JSON|@FILE>]`
- `cron delete <UUID>`
- `cron run <UUID>`

```bash
fusionpanel-cli cron create --name nightly-cleanup --schedule "0 3 * * *" --command "/usr/local/bin/cleanup.sh" --enabled true
```

### 19. `security`
Manage security policies, secret rotation, and tenant isolation.

- `security list-policies`
- `security apply-policy [--node-id <ID>] --body <JSON|@FILE>`
- `security rollback-policy <ID>`
- `security rotate-secret --body <JSON|@FILE>`
- `security isolation-status`

```bash
fusionpanel-cli security isolation-status
```

### 20. `observability`
Query telemetry, alerts, status pages, and OpenTelemetry export status.

- `observability telemetry [--node-id <ID>]`
- `observability alerts [--active]`
- `observability create-alert --body <JSON|@FILE>`
- `observability status-pages [--slug <SLUG>]`
- `observability otel-status`

```bash
fusionpanel-cli observability alerts --active
fusionpanel-cli observability status-pages --slug public
```

### 21. `admin`
Manage users, API tokens, billing summaries, and tenants.

- `admin users`
- `admin create-user --body <JSON|@FILE>`
- `admin tokens`
- `admin create-token --body <JSON|@FILE>`
- `admin billing-summary [--reseller-id <ID>]`
- `admin tenants`

```bash
fusionpanel-cli admin users
```

### 22. `audit-verify`
Verify the cryptographic integrity of the audit log chain (`POST /v1/security/audit-chain/verify`).

```bash
fusionpanel-cli audit-verify
```

### 23. `ga-drill`
Execute a GA disaster-recovery drill (`POST /v1/ga/dr-drill [--body <FILE|->]`).

```bash
fusionpanel-cli ga-drill --body dr-drill.json
```

### 24. `iac`
Export infrastructure-as-code state (`GET /v1/admin/iac/export`).

- `iac export [--format <hcl|json>]` (default `hcl`)

```bash
fusionpanel-cli iac export --format hcl
```

### 25. `edge-cloud`
Manage Edge Cloud capabilities via nested subcommands:

- `edge-cloud geo-dns`: `list-policies`, `upsert-policy --body`, `list-probes`, `record-probe --body`, `resolve --body`
- `edge-cloud zero-trust`: `list-identities`, `register-identity --body`, `revoke-identity <ID>`, `get-hardware-policy`, `upsert-hardware-policy --body`, `list-bastion-sessions`, `issue-bastion-session --body`, `revoke-bastion-session <ID>`
- `edge-cloud storage`: `list-buckets`, `create-bucket --body`, `update-lifecycle <ID> --body`, `list-keys <ID>`, `issue-key <ID> --body`, `revoke-key <ID>`
- `edge-cloud compliance`: `list-controls`, `record-control --body`, `list-bundles`, `generate-bundle --body`
- `edge-cloud baremetal`: `list-profiles`, `create-profile --body`, `rollback-profile <ID>`, `cloud-init --body`, `complete-enroll <ID> --body`
- `edge-cloud sovereign-edge`: `list-pops`, `register-pop --body`, `partition-pop <ID> --body`, `resync-pop <ID> --body`

```bash
fusionpanel-cli edge-cloud geo-dns list-policies
```

### 26. `managed-paas`
Manage Managed PaaS services via nested subcommands:

- `managed-paas db-clusters`: `list`, `create --body`, `add-replica <ID> --body`, `failover <ID> --body`, `pitr-restore <ID> --body`
- `managed-paas brokers`: `list`, `create --body`, `create-acl <ID> --body`, `record-telemetry <ID> --body`
- `managed-paas edge-functions`: `create-kv-namespace --body`, `put-kv <NS_ID> <KEY> --body`, `get-kv <NS_ID> <KEY>`, `list`, `deploy --body`, `invoke <ID> --body`
- `managed-paas registry`: `list-repos`, `create-repo --body`, `push-artifact <ID> --body`, `admission-check <ID> --body`
- `managed-paas gitops`: `list-apps`, `create-app --body`, `reconcile <ID> --body`

```bash
fusionpanel-cli managed-paas db-clusters list
```

### 27. `ai`
Manage AI/GPU slices, inference endpoints, distributed training, vector stores, and agent sandboxes.

- `ai list-gpu-slices` | `allocate-gpu-slice --body <JSON|@FILE>`
- `ai list-endpoints` | `deploy-endpoint --body <JSON|@FILE>` | `meter-endpoint <ID> --body <JSON|@FILE>`
- `ai list-train-jobs` | `submit-train-job --body <JSON|@FILE>` | `checkpoint-train-job <ID> --body <JSON|@FILE>`
- `ai list-collections` | `create-collection --body <JSON|@FILE>` | `ingest-collection <ID> --body <JSON|@FILE>`
- `ai list-sandboxes` | `create-sandbox --body <JSON|@FILE>` | `execute-sandbox-tool <ID> --body <JSON|@FILE>`

```bash
fusionpanel-cli ai list-endpoints
```

### 28. `finops`
Manage FinOps, AIOps, carbon-aware scheduling, capacity marketplace, and billing v2.

- `finops list-costs` | `record-cost --body <JSON|@FILE>` | `register-spot-placement --body <JSON|@FILE>`
- `finops list-rightsizing` | `generate-rightsizing --body <JSON|@FILE>`
- `finops list-anomalies` | `record-anomaly --body <JSON|@FILE>` | `forecast-capacity --body <JSON|@FILE>` | `execute-self-heal --body <JSON|@FILE>`
- `finops list-carbon-telemetry` | `record-carbon-telemetry --body <JSON|@FILE>` | `schedule-carbon-workload --body <JSON|@FILE>`
- `finops list-capacity-listings` | `publish-capacity-listing --body <JSON|@FILE>` | `bid-capacity <ID> --body <JSON|@FILE>`
- `finops create-commitment --body <JSON|@FILE>` | `list-invoices` | `rate-usage --body <JSON|@FILE>`

```bash
fusionpanel-cli finops list-rightsizing
```

### 29. `mesh`
Manage developer portal, federation, cellular control-plane cells, 50k super-cells, and active-active consensus.

- `mesh list-marketplace` | `publish-marketplace --body` | `upsert-pwa-manifest --body` | `register-push-subscription --body`
- `mesh list-delegations` | `grant-delegation --body` | `revoke-delegation <UUID>` | `create-link --body` | `issue-invoice --body`
- `mesh list-cells` | `register-cell --body` | `upsert-cell-directory --body` | `simulate-10k --body`
- `mesh list-super-cells` | `register-super-cell --body` | `benchmark-50k --body`
- `mesh list-consensus-regions` | `register-consensus-region --body` | `commit-consensus-write --body` | `fence-consensus-region <ID> --body`

```bash
fusionpanel-cli mesh list-cells
```

### 30. `fleet-security`
Manage fleet livepatches, drains, SIEM/forensics, post-quantum TLS/SPIFFE, confidential TEE enclaves, airgap bundles, and eBPF guard policies.

- `fleet-security list-livepatches` | `apply-livepatch --body`
- `fleet-security start-drain --body` | `complete-drain <ID> --body`
- `fleet-security list-siem-connectors` | `configure-siem-connector --body`
- `fleet-security list-forensics-snapshots` | `lock-forensics-snapshot --body`
- `fleet-security get-pq-tls-policy` | `upsert-pq-tls-policy --body` | `list-spiffe-rotations` | `rotate-spiffe-cert --body`
- `fleet-security list-enclaves` | `register-enclave --body` | `attest-enclave <ID> --body`
- `fleet-security list-airgap-bundles` | `export-airgap-bundle --body` | `import-airgap-bundle <ID> --body`
- `fleet-security list-ebpf-policies` | `upsert-ebpf-policy --body` | `record-ebpf-event --body`

```bash
fusionpanel-cli fleet-security list-ebpf-policies
```

### 31. `governance`
Manage IaC parity, admission policies, continuous OTel profiles & SLO burn (`S83`), live volume migrations, and SLSA Level 4 / VEX supply-chain posture.

- `governance iac-list` | `iac-apply --body` | `iac-drift <ID> --body`
- `governance policy-list` | `policy-upsert --body` | `policy-evaluate --body`
- `governance otel-profiles [--trace-id <ID>] [--service-name <NAME>]`
- `governance otel-record-profile --body`
- `governance otel-slo-burn --body`
- `governance migration-list` | `migration-start --body` | `migration-cutover <ID> --body`
- `governance slsa-record --body` | `slsa-vex --body` | `slsa-verify --body`

```bash
fusionpanel-cli governance otel-profiles --service-name fusionpanel-api
```

### 32. `release-gates`
Record and inspect chaos certification, penetration test findings, hardening gamedays, and GA v3/v4 release readiness gates.

- `release-gates chaos-cert --body`
- `release-gates pentest-record --body` | `pentest-remediate <ID> --body` | `security-signoff`
- `release-gates ga-v3-benchmark --body` | `ga-v3-dr-drill --body` | `ga-v3-signoff --body` | `ga-v3-status`
- `release-gates gameday-v2 --body` | `redteam-record --body` | `v4-gate-status`
- `release-gates ga-v4-benchmark --body` | `ga-v4-signoff --body` | `ga-v4-status`

```bash
fusionpanel-cli release-gates ga-v4-status
```
