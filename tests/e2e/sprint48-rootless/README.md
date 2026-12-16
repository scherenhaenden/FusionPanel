# Rootless K3s feasibility probe

The hosted probe checks rootless Podman and a transient user systemd scope
with cgroup v2 delegation. When prerequisites exist, it downloads the pinned
K3s release and its published checksum to private scratch space, starts a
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
