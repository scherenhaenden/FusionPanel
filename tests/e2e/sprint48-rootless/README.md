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

## Worker acceptance

After the diagnostic, the hosted Ubuntu 22.04 job attempts a real K3s rootless
server in a transient systemd user service. It requires the existing host
settings to permit user namespaces, delegated cgroups and IP forwarding.
The service is bounded to 3 GiB, two CPUs and 512 tasks. The workflow downloads
and verifies K3s and kubectl in private scratch and extracts the slirp4netns
packages without installing them. It never changes sysctls or AppArmor.

The fixture uses the real FusionPanel API to deploy an unprivileged Nginx
image resolved to a digest, checks a real HTTP response and access logs,
waits for pod metrics, scales to two pods and back to zero, and deletes the
managed resources. It uses a transient user service and removes its private
data on exit. Failure to start K3s or obtain metrics fails the gate.

This is single-node rootless K3s acceptance. The Ubuntu 24.04 diagnostic
may report blocked user namespaces. Production installation, ingress
routing, multi-node scheduling and TLS issuance are outside this gate.
