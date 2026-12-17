# Isolated K3s workload qualification

The hosted workflow boots a pinned Debian Bookworm cloud image with QEMU TCG.
It runs a real single-node K3s server and agent inside the disposable guest.
The guest uses a restricted QEMU network without host forwarding. K3s and its
air-gap images are pinned by SHA-256, and the Debian image by SHA-512.

A locally generated non-root OCI workload is imported into the guest's
containerd. The real FusionPanel API deploys its site resources, scales to two
ready pods, retrieves actual pod logs, scales down, and deletes the resources.
The test checks the final resource and pod state. No external credentials or
production services are used.

The runner requires 12 GiB free disk and 5 GiB available memory before boot.
The guest uses 2 vCPUs, 4 GiB RAM and a 12 GiB sparse disk. Cargo uses two
build jobs. The host does not install packages or start host services.
The run-specific scratch directory is removed on exit. Guest-only processes
and files disappear when the VM powers off.

This is an API qualification on single-node K3s. Browser interaction, ingress
routing, external TLS, multi-node failover and production cluster behavior
remain separate gates. The workflow fails if the VM, node, workload, log marker,
or cleanup checks fail. A timeout is a failure.
