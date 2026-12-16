# Sprint 50 release provenance rehearsal

The hosted dry-run creates a source archive from the exact checkout, generates
an ephemeral Ed25519 key, signs an in-toto Statement v1 with a SLSA provenance
v1 predicate in a DSSE envelope, and verifies the signature and artifact digest.
The verifier also checks the expected repository, commit, ref and workflow run.
The job checks rejection of a modified artifact and an unrelated public key.
Keys and artifacts are removed when the job exits. No release, tag, artifact
upload or external signing service is used.

The signing key is generated within the same runner. This proves the signing
and verification mechanics only. It provides no independent identity, public
transparency record or official release trust. The source archive is not the
production Debian package. Official signing policy, trusted key distribution,
binary package provenance and release publication remain separate gates.
