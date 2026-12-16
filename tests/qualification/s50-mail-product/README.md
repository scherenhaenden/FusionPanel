# Product mail roundtrip

The hosted workflow starts one resource-limited, networkless container using
the existing Sprint 50 Postfix/Dovecot fixture image. The real API and HTTP
agent run inside that container. The test provisions a domain and two mailboxes
through the authenticated API, checks that a foreign node cannot claim the
job, sends over certificate-verified SMTP STARTTLS/SASL, reads through IMAP
STARTTLS and rejects an invalid password. It then snapshots and restores the
Maildir and verifies subsequent delivery.

The fixture supplies an explicit reload hook to validate and reload services,
set the Dovecot users file group and set mailbox ownership. Restore uses
fixture-local tar operations with Dovecot stopped. It does not qualify a
product backup/restore API, external mail delivery, public DNS, DKIM signing
or production service installation. The separate DNSSEC/DKIM service gate
covers local cryptographic verification. Secrets are generated in memory and
are not printed. The workflow removes only its labeled container and image.
