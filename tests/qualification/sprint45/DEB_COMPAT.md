# Debian package compatibility gate

The hosted workflow builds the real Rust binaries in a Debian Bookworm
container and the frontend in a Node container. It creates one unsigned amd64
package and extracts that same package into Debian 12, Debian 13 and Ubuntu
24.04 containers in sequence. Each runtime checks package metadata, dynamic
linkage, API and CLI health, frontend serving, unit files and invalid-mode
handling for the agent and helper.

Containers run as the runner's non-root UID with capabilities dropped and a
read-only root filesystem. Runtime containers have no external network. The runner public CA bundle is
mounted read-only to provide the package's declared ca-certificates prerequisite.
Builds require network access to package registries. The job bounds CPU,
memory, process count and temporary storage and removes only its named
containers, newly pulled image tags and private scratch directory.

This gate does not install the package, resolve APT dependencies, run
maintainer scripts, start systemd units, sign or publish a release. It does
not establish full installation or upgrade compatibility. Those require a
separate disposable system with an init manager and appropriate privileges.
