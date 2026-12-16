# Rootless worker prerequisites

The hosted preflight checks whether the runner permits unprivileged user and
network namespaces and a delegated cgroup v2 scope through its existing
systemd user manager. It creates a temporary empty child cgroup only inside
that scope. It performs no installation, sysctl or AppArmor changes.

The result is diagnostic. A successful workflow means the probes completed,
and its log states which prerequisites are blocked. Even when the probes
succeed, K3s itself, its binary-specific AppArmor policy, actual pods,
logs and metrics require a separate worker acceptance run.

K3s documents rootless servers as experimental and requires cgroup v2
delegation. Ubuntu may also require an AppArmor policy installed by an
administrator. See https://docs.k3s.io/advanced#running-rootless-servers.
