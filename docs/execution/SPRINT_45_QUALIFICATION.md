# Sprint 45 qualification

The [Ubuntu systemd VM run](https://github.com/scherenhaenden/FusionPanel/actions/runs/49835018219)
passed on PR head `e55d0f0eb85313f28808523ce1c4611b83c80f95`.
[PR #924](https://github.com/scherenhaenden/FusionPanel/pull/924) was
merged into the sprint at `b3b388112814b37b035de17223af55c1d8f20839`.
The guest installed the built package, verified the three real systemd
services and CLI health, restarted services, reinstalled and removed the
package while preserving state. The [second hosted run](https://github.com/scherenhaenden/FusionPanel/actions/runs/49837149948)
also passed on that head.

The VM is a disposable Ubuntu guest using software emulation. The package
used in this run is built from the candidate source. Signed APT provenance
is tested separately with ephemeral keys. This does not establish a
production signing identity or a signed Debian installation.

The sprint remains open pending Debian full-system installation, the full
Playwright matrix on the integrated candidate and the remaining dependent
sprint gates. Earlier container compatibility checks cover Debian package
extraction and ABI, without a Debian systemd boot. Rootless Podman systemd
activation remains unqualified because the container lacks the required
system capabilities.
