# Signed packages

The manual **Qualify signed packages** workflow builds the checked-out
`master` commit in Debian 12. The requested stable version must match
`[workspace.package].version` in Cargo.toml. The workflow never publishes a
release or uploads an APT repository to a public server.

Configure the protected `package-signing` environment with required reviewers
and restrict it to `master`. Set `APT_PRIVATE_KEY` to an ASCII-armored private
GPG signing key, `APT_KEY_PASSPHRASE` to its passphrase when applicable, and
`APT_FINGERPRINT` to the full primary-key fingerprint. Rotate keys through the
normal trust-distribution process. The workflow uses GitHub OIDC for
Cosign signatures and GitHub's build provenance attestation for the package.

The resulting artifact includes the Debian package, an APT repository archive,
and Sigstore bundles. The archive contains signed `InRelease` and
`Release.gpg` metadata, package indexes and the public keyring. Verify the
key fingerprint through a trusted independent channel before configuring
clients. Never trust a key solely because it arrived with the repository.

To generate repository metadata from an existing package, use an isolated
`GNUPGHOME` containing the signing key and run
`packaging/build-apt-repo.sh PACKAGE.deb NEW_OUTPUT_DIR stable FINGERPRINT`.
The optional `FUSIONPANEL_APT_KEY_PASSPHRASE` is read through a file descriptor.
The output directory must not already exist. Metadata expires after 30 days
and must be regenerated and signed before expiry.

The workflow checks signed APT installation on disposable Debian 12, Debian 13
and Ubuntu 24.04 containers, one at a time. These checks do not boot systemd.
Release qualification still requires dedicated disposable VMs for systemd
startup, CLI and browser E2E, reboot and rollback. Record their results against
the exact package digest before publishing. No production service is touched
by the container matrix.
