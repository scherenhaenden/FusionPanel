# Kubernetes API smoke

The restricted GitHub-hosted workflow starts a real Kubernetes API server and
etcd on an internal Docker network. It generates an ephemeral CA and token,
and exercises FusionPanel's authenticated deployment, repeat reconciliation,
scale, status and deletion against the API server with a real kubectl client.
No container ports are published; the hosted runner accesses the app through its internal bridge address. Containers have CPU, memory
and PID limits. Cleanup checks ownership labels before removing resources.

There are no worker nodes, scheduler, controller manager, ingress controller,
cert-manager or metrics server. Deployments start at zero replicas. Scaling
checks the persisted API specification only. This does not qualify running
pods, rollout readiness, external ingress, TLS issuance, logs or metrics.
K3s installation and production connectivity remain unverified.

The workflow downloads a pinned kubectl binary and checks its published SHA-256.
The Kubernetes and etcd container image versions are pinned by tag.
