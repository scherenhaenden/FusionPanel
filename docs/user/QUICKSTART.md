# FusionPanel Quickstart Guide

Welcome to **FusionPanel**, a self-hosted control plane for Linux infrastructure. This guide walks you through your first web UI login, understanding API tokens vs. operator accounts, navigating the dashboard, and customizing your theme and brand colors.

---

## 1. API Token vs. Web Operator Bootstrap

FusionPanel separates **programmatic API/CLI authentication** from **web UI operator login**:

| Credential Type | Where It Is Created | Where It Is Used |
| --- | --- | --- |
| **Admin API Token** (`FUSIONPANEL_ADMIN_TOKEN`) | Environment variable passed to `fusionpanel-api` at startup | `fusionpanel-cli` (`FUSIONPANEL_TOKEN`), HTTP `Authorization: Bearer <token>` headers, SDKs, Terraform |
| **Web Operator Account** (username + password) | Created in the control-plane SQLite store via `fusionpanel-cli bootstrap operator` | Web UI sign-in form at `/login` (`POST /v1/auth/login`) |

> **Important:** You cannot paste `FUSIONPANEL_ADMIN_TOKEN` into the web UI `/login` form. Doing so returns **`Invalid credentials`**. Always bootstrap a web operator account before signing in through a browser.

### Bootstrap Your First Web Operator

Run the bootstrap command on the control-plane host (pointing `--database-url` to your `fusionpanel.db`):

```bash
fusionpanel-cli --json bootstrap operator \
  --database-url /var/lib/fusionpanel/fusionpanel.db \
  --username admin \
  --password '<strong-password>'
```

Verify the control-plane API is healthy:

```bash
curl -fsS http://127.0.0.1:8080/v1/health
```

---

## 2. First Login

1. Open FusionPanel in your browser (for example, `http://127.0.0.1:8080/login` directly or via an SSH tunnel `ssh -L 8080:127.0.0.1:8080 user@server`).
2. Optionally select your preferred interface language using the **Language** selector in the top-right corner of the login card.
3. Enter the **Username** and **Password** created during `bootstrap operator`.
4. Click **Sign in**.

Upon success, FusionPanel redirects you to the **Dashboard** (`/`).

---

## 3. Navigating the Dashboard

Once signed in, the interface is organized into three regions:

```mermaid
flowchart LR
    Top["Top Bar: Brand Mark · Language · Theme Toggle · Sign Out"]
    Side["Left Sidebar: Core Hosting · Infrastructure · v2.1–v4.0 Consoles"]
    Main["Main Workspace: Active Console View & Actions"]
    Top --> Main
    Side --> Main
```

### Top Navigation Bar
- **Brand Mark & Name** — Links back to `/` (Dashboard).
- **Language Selector** — Switches UI localization on the fly.
- **Theme Toggle** (Sun / Moon icon) — Toggles between **Light** and **Dark (Black)** mode.
- **Sign Out** — Ends your web session and clears local session state.

### Left Sidebar
- **Core Hosting & Data:** `Dashboard` (`/`), `Websites` (`/websites`), `Databases` (`/databases`), `DNS` (`/dns`), `Mail` (`/mail`), `Backups` (`/backups`), `Files` (`/files`), `Cron Jobs` (`/cron`), `WordPress` (`/wordpress`).
- **Infrastructure & Operations:** `Security` (`/security`), `Administration` (`/administration`), `Nodes` (`/nodes`), `Jobs` (`/jobs`), `Containers` (`/containers`), `Deployments` (`/deployments`), `Migrations` (`/migrations`), `Observability` (`/observability`).
- **v2.1–v4.0 Consoles:** `Edge & Zero-Trust` (`/edge-cloud`), `Managed PaaS` (`/managed-paas`), `AI & GPU` (`/ai-platform`), `FinOps & Green` (`/finops-green`), `Portal & Mesh` (`/portal-federation`), `Fleet & PQ Security` (`/fleet-security`), `Governance & IaC` (`/governance-ops`), `Release Gates v3/v4` (`/release-gates`).

### Dashboard Overview (`/`)
The main Dashboard displays:
- **Control Plane Health & Capabilities** — API status and enabled/unavailable host capabilities.
- **Live Node Telemetry** — CPU usage (%), Memory used (%), and Disk I/O operations for the selected node (refreshes every 30 seconds; samples older than 90 seconds are marked stale).
- **Alert Rules & Active Alerts** — Create threshold-based alert rules (`above`/`below`) with optional webhook delivery, and inspect recent alert deliveries.
- **Recent Jobs** — Quick view of queued, running, completed, or failed background tasks.

---

## 4. Light / Dark (Black) Theme & Color Customization

### Switching Light and Dark Mode
Click the **Sun / Moon** icon in the top-right navigation bar.
- Your preference is saved in browser `localStorage` under the `theme` key (`light` or `dark`).
- If no preference is saved, FusionPanel follows your operating system's `prefers-color-scheme` setting.

### Customizing Brand & Accent Colors
Administrators can customize the panel's accent color and branding without editing code:

1. Navigate to **Administration** (`/administration`) in the left sidebar.
2. Open the **Resellers & White-Label** panel.
3. Configure:
   - **Brand Name** (`brand_name`) — Updates the navbar title and browser tab title.
   - **Primary Color** (`primary_color`) — Hex color (`#RGB` or `#RRGGBB`, default `#2563eb`). Sets the `--brand-primary` CSS variable used for primary buttons and the top navbar accent border.
   - **Logo URL** (`logo_url`) — HTTPS or same-origin image URL shown in the navbar and login screen.
   - **Custom Domain** (`custom_domain`) & **Footer Text** (`footer_text`).
4. Save the profile to apply changes immediately across the UI.

---

## Next Steps

- Read the [User Manual](USER_MANUAL.md) for a complete console-by-console reference.
- Follow the [Tutorials](TUTORIALS.md) to deploy your first site, database, backup, and remote node.
- Check [Troubleshooting](TROUBLESHOOTING.md) if you encounter login, theme, Nginx, or SSH tunnel issues.
