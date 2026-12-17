# Rootless Podman systemd qualification

The [systemd probe](https://github.com/scherenhaenden/FusionPanel/actions/runs/49823727427)
booted systemd and ran a hardened transient unit in rootless Podman on the
GitHub-hosted Ubuntu runner. The [package lifecycle attempt](https://github.com/scherenhaenden/FusionPanel/actions/runs/49825074191)
built and installed the actual package in an Ubuntu 24.04 container. The three
packaged services failed with `217/USER` and `Failed to keep CAP_SYS_ADMIN:
Operation not permitted`. No host capabilities or unit hardening were changed.

This is a blocked system-service gate. The successful transient unit does not
qualify the packaged services, Nginx integration, or a full system boot. The
existing user-systemd and signed package checks remain separate evidence.
