# Sprint 43 rootless Podman preview

Podman is an opt-in alternative for a limited static-image workflow. Select
`podman-dockerfile` on a Git target and bind the target to an eligible node.
A signed webhook or the authenticated host build endpoint queues the operation.
The node rejects a build-system mismatch with its protected inventory.

The root-owned, mode-0600 build inventory must provision a unique dedicated
unprivileged `build_user` and canonical private mode-0700 `scratch` per project.
For preview operations add `podman_preview` with integer `host_port` and
`container_port`. The host port must be unique. The inventory's `flavor`
must be `podman-dockerfile`, and `builder` must be absent. The protected
`fusionpanel-build` helper and existing node inventory controls remain
required. Provision Podman, slirp4netns, rootless user namespaces and a
short enough scratch path for the Podman runroot socket. Operators must
provide filesystem quotas and network policy appropriate to the workload.
The listener is bound to IPv4 loopback. The container uses a read-only
filesystem, dropped capabilities, an unprivileged user and resource limits.

The initial Containerfile subset starts with `FROM scratch` and supports
COPY, ENTRYPOINT, CMD, EXPOSE, USER, WORKDIR, ENV and LABEL. RUN, ADD,
external base images, build networking and multi-stage builds are rejected.
Builds require a pinned full Git revision over HTTPS. This backend does not
replace Docker, Nixpacks, Buildpacks or Compose. Compose lifecycle and GPU
operations remain on their existing paths. A preview is removed through the
existing preview cleanup operation. No automatic Podman idle controller is
provided.

The hosted qualification runs the real driver against a loopback HTTPS Git
server and a rootless Podman store. It checks the HTTP preview, stop/start
and removal. This is driver-level evidence. The test does not provision the
production root-owned inventory or execute the privileged agent-to-helper
handoff, and does not qualify a full signed-webhook-to-host journey. Existing
webhook tests cover the separate API path. Production account provisioning,
external network policy, filesystem quotas and Docker Compose equivalence
remain unqualified.
