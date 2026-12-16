# Restic SFTP acceptance

The hosted workflow starts AsyncSSH as the runner user on a randomly assigned
loopback port. It creates fresh host and client keys in a private temporary
directory, pins the host key, and exposes an initially empty virtual SFTP root.
The fixture has no shell or forwarding handler. AsyncSSH's virtual root follows
pre-existing symlinks, so the fixture creates no links to external paths and
must never be pointed at existing data.

The ignored Rust test uses the real Restic executable and SSH client. It
creates two site snapshots, restores one to a fresh destination, rejects the
other site's snapshot and a forged tag, rejects an existing destination, and
checks wrong client and host keys. This verifies driver authorization using a
shared repository. It does not establish server-side tenant isolation,
production SSH deployment, or a full host disaster-recovery exercise.

For production, the root-managed inventory can supply `credentials.sftp_transport`
with `port`, `identity_file`, and `known_hosts`. Both files and their parent
directories must be protected and root-owned. The private key must have no
group or other permissions. Explicit transport settings disable SSH agent use
and require a matching pinned host key. Existing SSH-agent configurations remain
available when the transport is omitted.
