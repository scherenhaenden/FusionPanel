# FusionPanel Troubleshooting Guide

This guide covers common user-facing issues, their root causes, and step-by-step recovery actions.

---

## 1. Login Shows `"Invalid credentials"` When Using an API Token

### Symptom
You paste `FUSIONPANEL_ADMIN_TOKEN` into the web UI `/login` form (as username or password) and receive **`Invalid credentials`** or **`Login failed`**.

### Cause
`FUSIONPANEL_ADMIN_TOKEN` is a **bearer token** for `fusionpanel-cli` and HTTP API requests (`Authorization: Bearer <token>`). It is **not** a web UI operator account. The web UI `/login` form authenticates against operator user records stored in `fusionpanel.db`.

### Resolution
1. On the control-plane host, bootstrap a web operator account:
   ```bash
   fusionpanel-cli --json bootstrap operator \
     --database-url /var/lib/fusionpanel/fusionpanel.db \
     --username admin \
     --password '<strong-password>'
   ```
2. Return to `/login` in your browser and sign in with `admin` and the password you just set.
3. Keep `FUSIONPANEL_ADMIN_TOKEN` only for CLI/API automation:
   ```bash
   FUSIONPANEL_TOKEN="$FUSIONPANEL_ADMIN_TOKEN" fusionpanel-cli --json capabilities
   ```

---

## 2. Contrast Issues or Resetting Theme & Brand Colors

### Symptom
Text, buttons, or borders have poor contrast after switching themes or configuring a custom white-label `primary_color`, or the UI is stuck in dark/light mode.

### Cause
- Light/dark mode is persisted in browser `localStorage` (`theme` = `'light'` or `'dark'`).
- Custom brand accent colors (`--brand-primary`) are stored in the White-Label profile and cached in `localStorage` under `fusionpanel-domain-brand`.

### Resolution
1. **Toggle Light/Dark Theme:** Click the **Sun / Moon** icon in the top-right navbar.
2. **Reset Browser Theme Cache:** Open browser DevTools Console and run:
   ```js
   localStorage.removeItem('theme');
   localStorage.removeItem('fusionpanel-domain-brand');
   location.reload();
   ```
3. **Reset White-Label Accent Color:**
   - Go to **Administration** (`/administration`) → **Resellers & White-Label**.
   - Set **Primary Color** (`primary_color`) back to the accessible default `#2563eb` and save.

---

## 3. Nginx Include Missing or Site Config Not Loaded

### Symptom
A newly created website does not serve traffic, returns the default Nginx welcome page, or Nginx reload fails with a missing include under `/etc/nginx/fusionpanel`.

### Cause
The system `/etc/nginx/nginx.conf` does not include FusionPanel's managed virtual-host directory (`/etc/nginx/fusionpanel/*.conf`), or a site's `nginx_include` file has not been written/reloaded by `fusionpanel-agent`.

### Resolution
1. Verify that `/etc/nginx/nginx.conf` (inside the `http { ... }` block) includes the managed FusionPanel directory:
   ```nginx
   include /etc/nginx/fusionpanel/*.conf;
   ```
2. Ensure `/etc/nginx/fusionpanel` exists and is readable by Nginx:
   ```bash
   sudo mkdir -p /etc/nginx/fusionpanel
   sudo nginx -t
   ```
3. If `nginx -t` succeeds, reload Nginx:
   ```bash
   sudo systemctl reload nginx
   ```
4. Check **Jobs** (`/jobs`) in the web UI for any failed site-provisioning job, then re-apply or recreate the site in **Websites** (`/websites`).

---

## 4. Accessing Loopback-Bound FusionPanel via SSH Tunnel

### Symptom
`fusionpanel-api` is listening only on `127.0.0.1:8080` (the safe default), so `http://<server-ip>:8080` times out or refuses connections from your workstation.

### Cause
By default (`FUSIONPANEL_LISTEN=127.0.0.1:8080`), the control-plane API binds to loopback only and is not exposed on public network interfaces.

### Resolution
Open an SSH local port-forwarding tunnel from your workstation to the server:

```bash
ssh -N -L 8080:127.0.0.1:8080 user@your-server-ip
```

Then open **`http://127.0.0.1:8080/login`** in your local browser.

- **If local port `8080` is already in use** on your workstation, forward a different local port (for example, `18080`):
  ```bash
  ssh -N -L 18080:127.0.0.1:8080 user@your-server-ip
  ```
  Then open **`http://127.0.0.1:18080/login`**.
- **Note for remote nodes:** Do not use an SSH tunnel or `FUSIONPANEL_ADMIN_TOKEN` to register remote worker nodes; use a pre-provisioned node token as described in [Tutorial 4](TUTORIALS.md#tutorial-4-register-a-remote-node).

---

## 5. Additional Common Issues

| Issue | Likely Cause | Quick Fix |
| --- | --- | --- |
| Dashboard shows `"You are not authorized to view live telemetry and alerts."` | Session expired or operator role lacks telemetry permissions. | Sign out and sign back in at `/login`, or verify role permissions in **Administration** (`/administration`). |
| Node metrics show **Stale** badge | Last metric sample is older than 90 seconds. | Check that `fusionpanel-agent` is running on the node and `/v1/nodes/{id}/heartbeat` is succeeding. |
| Database or Website stays in `creating` state | `fusionpanel-agent` is offline or a job failed. | Open **Nodes** (`/nodes`) to verify agent heartbeat, and inspect **Jobs** (`/jobs`) for error details. |
