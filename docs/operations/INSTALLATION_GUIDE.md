# FusionPanel Installation Guide

This guide covers installing FusionPanel on Linux (`x86_64` / `aarch64` via `.tar.gz` or `amd64` Debian Bookworm via `.deb`), building release packages locally, bootstrapping the initial operator, configuring Nginx, and accessing the loopback-bound control plane over an SSH tunnel.

---

## 1. Supported Platforms & Dependencies

- **Tarball installer (`packaging/install.sh`)**: Debian, Ubuntu, RHEL, AlmaLinux, CentOS, and Rocky Linux (`x86_64` or `aarch64`). Requires `curl`, `systemctl`, `tar`, `useradd`, `groupadd`, `getent`, `id`, `mktemp`, and `openssl`.
- **Debian package (`.deb`)**: Debian Bookworm (`amd64`). Depends on `ca-certificates`, `libc6 (>= 2.36)`, `openssl`, `passwd`, `systemd`; recommends `nginx`.

---

## 2. Option A: Install via `install.sh` (`.tar.gz`)

Run the installer as `root`:

```bash
# Install the latest stable release on default port 8080
sudo ./packaging/install.sh

# Install a specific release or prerelease tag on a custom port
sudo ./packaging/install.sh --version '2026.11.08.16.30.123.gabcdef123456' --port 8080

# Preview actions without modifying the host
sudo ./packaging/install.sh --dry-run
```

### What `install.sh` Does

1. **System accounts & groups**:
   - Creates the `fusionpanel` system group and `fusionpanel` system user (`/sbin/nologin`, home `/var/lib/fusionpanel`).
   - Creates an empty `fusionpanel-nginx` system group (refusing pre-existing groups with supplementary members or primary-GID accounts).
2. **Versioned layout**:
   - Extracts `fusionpanel-api`, `fusionpanel-agent`, `fusionpanel-cli`, `fusionpanel-nginx-helper`, `systemd/` units, `packaging/nginx-include.sh`, and `frontend/dist/` into `/usr/local/lib/fusionpanel/versions/<VERSION>/bin/`.
   - Atomically updates `/usr/local/lib/fusionpanel/versions/current` and links binaries into `/usr/local/bin/`.
3. **Configuration & credentials**:
   - Generates a random 32-byte hex `FUSIONPANEL_ADMIN_TOKEN` if not already present and writes `ADMIN_TOKEN=<token>` to `/etc/fusionpanel/initial-credentials.txt` (mode `0600`).
   - Writes `/etc/fusionpanel/fusionpanel.env` and `/etc/fusionpanel/fusionpanel-agent.env` (`root:root`, mode `0600`). Existing regular `fusionpanel-agent.env` files are preserved on upgrades.
   - Creates private `fusionpanel:fusionpanel` directories `/var/lib/fusionpanel` and `/var/log/fusionpanel`.
4. **Systemd & Nginx**:
   - Installs the three systemd units into `/etc/systemd/system/`, runs `systemctl daemon-reload`, and enables `fusionpanel.service`, `fusionpanel-agent.service`, and `fusionpanel-nginx-helper.service`.
   - Runs `packaging/nginx-include.sh` (non-fatal warning if Nginx is not yet configured).

---

## 3. Option B: Install via `.deb` Package

If you have a built `fusionpanel_<version>_amd64.deb` package:

```bash
sudo dpkg -i fusionpanel_*.deb
sudo apt-get install -f
```

The `.deb` package installs the same binaries, systemd units, and `postinst` setup (including `fusionpanel` / `fusionpanel-nginx` accounts, `/etc/fusionpanel/` environment files, and service enablement).

---

## 4. Building Packages Locally (`build-package.sh`)

To build `.tar.gz`, `.deb`, and `SHA256SUMS` from a repository checkout on `x86_64` Linux (requires Rust, Node.js 20+ with `npm`, and optionally `dpkg-dev`):

```bash
bash packaging/build-package.sh ci-local /tmp/fusionpanel-package
```

- Produces `fusionpanel-<label>-debian-x86_64.tar.gz`, `fusionpanel-debian-x86_64.tar.gz`, and `SHA256SUMS`.
- When `dpkg-deb` is available (or `FUSIONPANEL_BUILD_DEB=1`), also invokes `packaging/build-deb.sh` to produce the `.deb` package. Set `FUSIONPANEL_BUILD_DEB=0` to skip `.deb` generation.
- For tagged releases, pass the release manifest JSON as the third argument: `packaging/build-package.sh <label> <output_dir> <manifest_path>`.

---

## 5. Systemd Services

FusionPanel runs three systemd units:

| Unit | User / Group | Purpose |
| :--- | :--- | :--- |
| `fusionpanel.service` | `fusionpanel:fusionpanel` | Control-plane API (`127.0.0.1:8080`), SQLite DB at `/var/lib/fusionpanel/fusionpanel.db`, serves `frontend/dist`. |
| `fusionpanel-agent.service` | `fusionpanel:fusionpanel` (+ `SupplementaryGroups=fusionpanel-nginx`) | Local node agent connecting to `http://127.0.0.1:8080` and talking to the Nginx helper socket. |
| `fusionpanel-nginx-helper.service` | `root:fusionpanel-nginx` | Privileged helper listening on `/run/fusionpanel-nginx/nginx-helper.sock` for bounded `site.apply` / `site.delete` operations. |

Start and verify all three services:

```bash
sudo systemctl start fusionpanel-nginx-helper.service fusionpanel.service fusionpanel-agent.service
sudo systemctl status fusionpanel.service fusionpanel-agent.service fusionpanel-nginx-helper.service
```

---

## 6. Initial Credentials & Bootstrapping an Operator

1. Inspect the generated admin token (created once on initial install):
   ```bash
   sudo cat /etc/fusionpanel/initial-credentials.txt
   ```
2. Bootstrap the initial web/CLI operator user into `/var/lib/fusionpanel/fusionpanel.db`:
   ```bash
   sudo -u fusionpanel fusionpanel-cli bootstrap operator \
     --database-url /var/lib/fusionpanel/fusionpanel.db \
     --username admin
   ```
   If `--password` is omitted, `fusionpanel-cli` generates and prints a 16-character random password alongside the `user_id` and `tenant_id`. Store these credentials securely.

---

## 7. Nginx Configuration (`/etc/nginx/conf.d/*.conf`)

Website provisioning requires an active Nginx configuration that includes `/etc/nginx/conf.d/*.conf;`.

`packaging/nginx-include.sh` inspects `nginx -T -c /etc/nginx/nginx.conf` and creates `/etc/nginx/conf.d/fusionpanel.conf` (containing `include /etc/nginx/fusionpanel/sites-enabled/*.conf;`) only when:
- `/etc/nginx/conf.d/*.conf;` is active in the running Nginx configuration.
- `/etc/nginx/conf.d` and `/etc/nginx/fusionpanel` are real, root-owned, non-world/group-writable directories (no symlinks).
- `nginx -t` passes after writing the fragment.

If Nginx was installed after FusionPanel, run the include helper and reload Nginx manually:

```bash
sudo /usr/local/lib/fusionpanel/versions/current/bin/packaging/nginx-include.sh
sudo nginx -t && sudo systemctl reload nginx
```

---

## 8. Accessing the Control Plane via SSH Tunnel

By default, `fusionpanel-api` binds strictly to loopback (`FUSIONPANEL_LISTEN=127.0.0.1:8080`). To access the web UI or API securely from a workstation without exposing port `8080` publicly, forward it over SSH:

```bash
ssh -N -L 8080:127.0.0.1:8080 operator@<server-ip>
```

Then open `http://127.0.0.1:8080` in your local browser or target `http://127.0.0.1:8080` with `fusionpanel-cli`.
