# Debian Bookworm systemd qualification

The hosted `s45-debian-vm.yml` workflow builds the Debian package and boots a
disposable, network-disconnected Bookworm cloud guest with QEMU TCG. The guest
checks its distribution and installed dependencies, installs the package,
checks all three systemd units and CLI health, restarts services, reinstalls
the package, and removes it while checking that state remains.

The host runner must be GitHub-hosted and unprivileged, with at least 12 GiB
free on /tmp. QEMU is limited to 2 virtual CPUs and 2 GiB RAM. Packages are
downloaded and extracted into a run-specific temporary directory without
installing host packages. The Debian image is pinned by release and SHA-512.
The package is built on Ubuntu 22.04 for a glibc baseline compatible with
Bookworm. Guest installation runs only inside the disposable VM.

Run the workflow through a same-repository pull request from
`feat/s45-debian-vm` to `sprint-45`. A missing dependency, checksum mismatch,
boot timeout, failed service, or missing guest pass marker fails the job.
The scratch directory is removed on exit. This test does not qualify upgrades
between distinct releases, other architectures, or production installations.
