# DNS and mailbox restore fixture

The hosted-only fixture uses an internal Docker network without published
ports. The Linux runner connects to the private bridge addresses. It builds the existing Sprint 11 Postfix, Dovecot and OpenDKIM image,
runs BIND separately, and limits container memory, CPU and process counts.
The workflow checks disk space before starting. Cleanup removes only resources
with the run-specific label and the scratch directory.

The test verifies authoritative DNS answers before a zone change, after the
change, and after restoring the original zone. It sends a synthetic message
through authenticated SMTP STARTTLS, reads it over certificate-verified IMAP
STARTTLS, rejects an invalid password, snapshots the Maildir, restores it after
a second delivery, and verifies a subsequent delivery. The post-snapshot
message must be absent after restore. Credentials are generated in memory.

This is a service-level acceptance test. It does not exercise the FusionPanel
API or agent, DNSSEC chain validation, DKIM/SPF verification, external mail
delivery, reputation, webmail, antispam, or production backup tooling.
Sprint 42 has separate BIND DNSSEC signing evidence. The test uses a local
fixture certificate and synthetic domains and makes no production changes.
