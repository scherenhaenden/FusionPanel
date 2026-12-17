# Managed Compose volumes

The executable Compose subset supports explicitly declared named volumes mounted
under `/data` in a service. Each volume belongs to one tenant, node and stack.
Images must be digest-pinned and already present on the node. Services run as
UID/GID 65534 with a read-only root filesystem, dropped capabilities, and fixed
resource limits. A writable mount requires an image whose `/data` directory
is initialized with permissions for that UID. Docker copies image contents into
an empty named volume on first use.

```yaml
services:
  app:
    image: example/app@sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa
    volumes:
      - data:/data
volumes:
  data:
```

A mount may use `data:/data:ro`. Host paths, external volumes, arbitrary volume
options, secrets and privileged configurations are unsupported.

Use the existing authenticated deploy, stop and remove endpoints with an
Idempotency-Key. Removing the runtime preserves its named volumes. Redeploying
the same stack reuses them. To destroy retained data, first remove the runtime,
then POST to `/v1/containers/compose/stacks/{id}/purge` with an
Idempotency-Key and `{"confirm_stack_id":"<id>"}`. Purge requires delete
permission and an exact stack ID. Definition deletion is rejected while
retained volumes require purging. Failed operations require reconciliation on
the assigned node. Volume contents are not backed up by this operation.

The hosted acceptance fixture uses a real Docker daemon and Compose, a
loopback registry and a synthetic non-root workload. It checks persistent
writes across stop/start and removal/redeployment, cross-tenant denial, purge
confirmation and actual volume removal. It does not qualify backup/restore,
volume migration, third-party volume drivers or production hosts.
