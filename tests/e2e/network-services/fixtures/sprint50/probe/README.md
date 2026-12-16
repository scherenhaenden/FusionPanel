# Agent DNS probe qualification

The hosted fixture starts an unprivileged authoritative BIND instance on an
ephemeral loopback port and invokes the real agent DNS probe. It checks A,
AAAA, CNAME, MX, TXT, an alias chain, a mismatched expected value and a
missing name. The parser also has negative tests for malformed or unrelated
responses. No host DNS service is changed.

This qualifies the read-only agent driver. It does not qualify the API-to-node
job path. The current DNS zone record has no node binding and the existing
DNS API enqueues untargeted operations. Before enabling product writes or
exposing this probe through a new job path, persist an authorized tenant/zone
to registered node binding, target the job to that node, verify the binding
when claiming and reconciling, and define rebinding and in-flight job fencing.
