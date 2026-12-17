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

## Browser acceptance

The Sprint 48 hosted UI workflow builds the real frontend and serves it from
the FusionPanel API. Playwright signs in as the bootstrapped operator, selects
a website and its pre-provisioned cluster, deploys with zero replicas, scales
the Deployment to one and back to zero, and confirms deletion. The API and
Kubernetes state are real. No controller or kubelet runs, so scaling verifies
the desired replica count only. Pod logs and K3s acceptance remain open.

Cluster registration remains an operator inventory operation. The UI lists
the tenant's configured clusters and does not accept kubeconfig credentials.
The browser workflow requires the bootstrap tenant fix in PR #870.
