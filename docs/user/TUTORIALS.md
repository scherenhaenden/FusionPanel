# FusionPanel Tutorials

These end-to-end walkthroughs guide you through the four most common FusionPanel workflows: deploying a website with TLS, creating a database, configuring Restic backup and restore, and registering a remote node.

---

## Tutorial 1: Deploy a Static or Runtime Site with TLS

**Goal:** Provision a static site or a Node.js/Python runtime site on `/websites` and enable HTTPS/TLS.

### Prerequisites
- At least one online node with `fusionpanel-agent` and Nginx installed.
- A domain name (e.g., `app.example.com`) whose DNS `A`/`AAAA` record points to your server's public IP (required for ACME/TLS validation).

### Steps (Web UI)
1. In the left sidebar, click **Websites** (`/websites`).
2. Click **New Website** (or **Create Site**) to open the creation modal.
3. Enter your **Domain** (FQDN, e.g., `app.example.com`).
   - For a **Static** site:
     - Select **Kind**: `static`.
     - Verify or customize **Document Root** (defaults to `/srv/fusionpanel/sites/app.example.com`).
   - For a **Runtime** site:
     - Select **Kind**: `runtime`.
     - Choose **Runtime** (`nodejs` or `python`), **Runtime Version** (e.g., `22-alpine`), **Entrypoint** (e.g., `server.js`), and **Port** (e.g., `3000`).
4. Submit the form. FusionPanel queues a provisioning job; monitor its progress in **Jobs** (`/jobs`) or wait for the site row to transition to active.
5. Click the site row to open **Site Detail**, then trigger **Issue TLS Certificate** (or enable HTTPS) once DNS propagation is confirmed.

### Verification
- Open `https://app.example.com` in your browser or run:
  ```bash
  curl -I https://app.example.com
  ```
- Confirm HTTP `200` (or your app's expected status) and a valid TLS certificate.

---

## Tutorial 2: Create a PostgreSQL or MariaDB Database

**Goal:** Provision a managed MariaDB or PostgreSQL database and generate scoped user credentials.

### Prerequisites
- Host database service (`mariadb` or `postgresql`) active on the target node and reported as available in **Dashboard** (`/`) capabilities.

### Steps (Web UI)
1. In the left sidebar, click **Databases** (`/databases`).
2. Click **Create Database**.
3. Fill in the dialog:
   - **Database Name:** Enter a valid identifier (`1–63` characters, alphanumeric or `_`, cannot start with a digit, e.g., `app_prod`).
   - **Engine:** Select `postgresql` or `mariadb`.
4. Submit the form. The database enters the `creating` state and polls automatically every 2 seconds until ready.
5. Once active, click **Create User / Credentials** on the database row.
6. Copy the generated username, password, host, and port from the **Credentials** modal (shown once).

### Verification
- Connect using the generated credentials from the host or application:
  ```bash
  # PostgreSQL
  psql -h 127.0.0.1 -U <generated_user> -d app_prod

  # MariaDB
  mariadb -h 127.0.0.1 -u <generated_user> -p app_prod
  ```
- Optionally inspect schemas using the **Database Explorer** panel on `/databases`.

---

## Tutorial 3: Configure Restic Backup & Restore

**Goal:** Register an encrypted Restic backup destination, create a snapshot, and test restoring it safely.

### Prerequisites
- A target site or database you want to back up.
- Storage credentials for your destination (`local` path, `sftp` server, or `s3` bucket) and a strong Restic repository passphrase.

### Part A: Add an Encrypted Restic Destination
1. In the left sidebar, click **Backups** (`/backups`).
2. Locate the **Encrypted Restic Destinations** section.
3. Choose the destination **Kind** (`sftp`, `s3`, or `local`), enter a **Name**, **Endpoint / Path**, **Bucket or Path**, **Username / Access Key**, **Secret**, and **Restic Password**.
4. Submit to save the destination. FusionPanel stores the encrypted destination and enables Restic snapshots.

### Part B: Create a Backup & Restic Snapshot
1. Click **New Backup** to open the **Backup Modal** (for a `site`, `database`, or `bundle` archive) or click **Create Restic Snapshot** in the Restic snapshots section.
2. Select the target and destination, then submit.
3. Wait for the backup job to complete and verify the snapshot appears in the **Restic Snapshots** / **Archive List** with a verified status.

### Part C: Restore Safely with the Restore Wizard
1. Click **Restore** on the snapshot or archive you want to recover.
2. In the **Restore Wizard**, choose an **isolated staging path** (recommended for verification) or target site/database.
3. Confirm and submit the restore job.

### Verification
- Check **Jobs** (`/jobs`) for `succeeded` status on the restore job.
- Inspect the restored files or database dump at the staging path before switching production traffic.

---

## Tutorial 4: Register a Remote Node

**Goal:** Join a remote Linux server running `fusionpanel-agent` to your control plane so it appears in **Nodes** (`/nodes`).

### Prerequisites
- Control-plane API (`fusionpanel-api`) reachable from the remote node (or via private network/TLS).
- Admin API token (`FUSIONPANEL_TOKEN`) on the control-plane host to pre-provision a node token.
- `fusionpanel-agent` installed on the remote node.

> **Security Note:** Remote agents cannot register directly using `FUSIONPANEL_ADMIN_TOKEN`. Admin-token auto-registration is restricted to loopback (`127.0.0.1`). Remote nodes must use a pre-provisioned node token.

### Steps
1. On the **control plane**, register the remote node and obtain its node token (via `POST /v1/nodes/register` or `fusionpanel-cli nodes register`):
   ```bash
   FUSIONPANEL_TOKEN="<your-admin-token>" fusionpanel-cli --json nodes register \
     --hostname worker-01.example.com
   ```
   Save the returned `node_id` and `node_token`.
2. On the **remote node**, configure `fusionpanel-agent` with the control-plane URL, `node_id`, and `node_token`, then start `fusionpanel-agent`:
   ```bash
   export FUSIONPANEL_API_URL="https://panel.example.com:8080"
   export FUSIONPANEL_NODE_ID="<node_id>"
   export FUSIONPANEL_NODE_TOKEN="<node_token>"
   fusionpanel-agent
   ```
3. In the web UI, open **Nodes** (`/nodes`) and click **Refresh nodes**.

### Verification
- `worker-01.example.com` appears in the **Nodes** table with a recent **Heartbeat** timestamp.
- Select the node on the **Dashboard** (`/`) to confirm live CPU, Memory, and Disk I/O telemetry is arriving.
