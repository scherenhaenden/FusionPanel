# DNSSEC, DKIM and mailbox restore fixture

The hosted-only fixture uses an internal Docker network without published ports.
The Linux runner connects to the private bridge addresses. Containers have
memory, CPU and process limits. The workflow checks disk space before starting.
Cleanup removes only resources with the run-specific label and the scratch directory.

The DNSSEC check creates a synthetic signed parent and child, with a DS record
and a locally provisioned parent trust anchor. BIND `delv` must validate the
chain, reject a deliberately altered signed zone, and validate after restoration.
This does not prove a public root/registrar chain or external DS rollover.

OpenDKIM signs real SMTP submissions. The test fetches the selector's RSA public
key from the fixture's authoritative BIND server and checks the relaxed/relaxed
body hash and RSA signature with OpenSSL. It also checks signature tampering
is rejected. The generated private key is ephemeral. This does not establish
external delivery, public DNS publication, reputation or SPF/DMARC acceptance.

The test sends a synthetic message through authenticated SMTP STARTTLS, reads it
over certificate-verified IMAP STARTTLS, rejects an invalid password, snapshots
the Maildir, restores it after a second delivery, and verifies a subsequent
delivery. The post-snapshot message must be absent after restore. Credentials
are generated in memory.

These are service-level checks. They do not exercise the FusionPanel API or
agent, webmail, antispam, or production backup tooling.
