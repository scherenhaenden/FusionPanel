# Rootless K3s feasibility probe

The hosted probe checks rootless Podman and a transient user systemd scope
with cgroup v2 delegation. If RootlessKit is absent, it downloads the official
v2.3.4 x86_64 archive into private scratch and checks a pinned SHA-256 digest
from the release's SHA256SUMS. The runner must already provide slirp4netns.
A bounded RootlessKit namespace check precedes the K3s download. When
prerequisites exist, it downloads the pinned K3s release and its published checksum to private scratch space, starts a
single rootless K3s server within a resource-limited delegated scope, and
requires a running workload, logs, scaling and deletion. It never uses sudo,
privileged containers, package installation or host configuration changes.
Only the task's transient scope and scratch directory are removed.

K3s describes rootless mode as experimental and documents additional Ubuntu
AppArmor requirements. Missing prerequisites or failed startup block the
probe. The raw server log and kubeconfig are kept private and removed.

This is a worker feasibility probe. It does not qualify FusionPanel API/UI,
TLS, metrics or multi-node operation. See
https://docs.k3s.io/advanced#running-rootless-servers-experimental.
