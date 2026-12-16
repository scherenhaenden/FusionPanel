# Disposable K3s workload acceptance

The hosted workflow boots a private Ubuntu guest with QEMU software emulation.
It downloads the pinned K3s binary and air-gap images and checks their published
SHA-256 sums. The guest has a restricted virtual network and no host mounts.
The payload contains a locally built, non-root static workload image and the
candidate API and CLI. All credentials are generated inside the guest.

The fixture uses the production Kubernetes inventory ownership checks and the
real K3s scheduler, kubelet and containerd. It deploys through the FusionPanel
HTTP API, waits for ready replicas, reads actual pod logs, scales to two ready
replicas, and deletes the managed resources. Browser acceptance and TLS
cert-manager acceptance are separate gates. Metrics-server and ingress traffic
are not qualified by this fixture.

The workflow removes only its run-specific temporary directory. Missing
prerequisites or a timeout fail the gate.
