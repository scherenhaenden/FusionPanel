# Signed package provenance qualification

The hosted qualification builds the actual API and CLI from the checked-out
commit, packages them with the repository's Debian builder, and generates a
short-lived GPG key in private scratch. It signs APT metadata with the existing
repository builder, uses a separately pinned public key in an isolated APT
client, and downloads the package without installing it. A modified InRelease
and a modified package must both be rejected.

The fixture also signs an in-toto statement containing the package and API/CLI
SHA-256 digests, source commit, repository, and CI invocation. Before signing,
it compares the extracted binaries with the compiled outputs. Verification
checks the signature with the pinned fixture key and checks the package
metadata, source, invocation and digests. Modified statements, binaries and
source expectations must fail.

The ephemeral key authenticates only this test run. The statement is produced
by the same CI job that builds the binaries, so it provides no independent
builder attestation or official release trust. Production signing, trusted
key distribution, GitHub/Sigstore attestation and publication remain separate.
This qualification does not install the package, run privileged maintainer
scripts, or validate system systemd services, upgrades or rollback.
