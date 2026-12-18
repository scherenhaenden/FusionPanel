# Getting started with FusionPanel

## Install and connect

Use a disposable Debian-compatible x86_64 server and follow the [packaging guide](../../packaging/README.md) with a real release tag. The packaged API binds to loopback by default. From a separate workstation, use an SSH tunnel to reach the installed UI.

```sh
ssh -N -L 28081:127.0.0.1:8080 your-user@your-server
```

Open http://127.0.0.1:28081 in your browser while the tunnel is running.

## Create the initial operator

On a fresh installation with SQLite state, use the bootstrap procedure in the [recovery handbook](../operations/OPERATOR_RECOVERY_HANDBOOK.md). The CLI accepts an optional password and generates one when omitted. On packaged systems, run with access to the existing control database.

```sh
sudo fusionpanel-cli bootstrap operator \
  --database-url /var/lib/fusionpanel/fusionpanel.db \
  --username admin
```

Keep the generated password private. Sign in with the username and password. The installer API token is for API authentication.

For an existing operator, use the account recovery procedure appropriate to the release. Bootstrapping another operator creates a new privileged identity and tenant.

## Create a website

1. Open Websites and select the create-site action.
2. Enter a test domain you control and choose an available hosting mode.
3. Review the configuration before submitting.
4. Open Jobs and wait for provisioning to finish. Inspect the error details if it fails.
5. Verify the site actually serves the intended content and its configured DNS/TLS behavior. Use a disposable domain or local test resolution during qualification.

## Databases and backups

Open Databases, choose the engine available on the target and enter a test database name. Verify the database exists before connecting an application. Use Backups and the [operator handbook](../operations/OPERATOR_HANDBOOK.md) to plan backup and restore, and test recovery to a separate destination.

## Lab evidence and limitations

During manual testing on 18 December 2026, Debian 13 ran FusionPanel 0.12.0-dev.1 (source 4aa42202). Initial web login with the API token failed. After bootstrap, API login and session verification returned HTTP 200. This is recorded lab evidence from that build. The generated-password variant, package installation from a fresh release, and the website workflow above still require current-release E2E verification.

The database creation modal exhibited a contrast defect in dark mode. See the [captured dialog](../assets/lab-database-contrast.png). The screenshot is a usability finding.
