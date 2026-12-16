# Unprivileged Kubernetes API acceptance

The GitHub-hosted workflow downloads pinned Kubernetes and etcd binaries,
checks their published SHA-256 sums, and runs them as ordinary processes.
All listeners bind to loopback. Private keys, tokens and databases live in a
temporary private directory. The fixture invokes the real FusionPanel API
with a real kubectl client to create, reconcile, scale and delete resources.

The log endpoint is checked for an honest failure when no pods exist.
There is no kubelet, scheduler or controller manager. Running workloads,
successful pod logs, ingress, metrics and K3s itself remain unverified.
K3s worker networking and mounts require privileges unavailable to this
fixture. The test does not qualify a full K3s deployment.

The opt-in API feature is debug-only and restricted to a non-root hosted
runner, a private directory under its home, and a loopback API endpoint.
Default builds retain the root-owned inventory and kubectl path. No Docker,
privileged commands or production endpoints are used. The fixture stops its
children and removes its temporary files on normal completion and failure.
