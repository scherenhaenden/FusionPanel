# Bound DNS write qualification

The hosted workflow starts disposable loopback BIND, API and two real agents.
It checks tenant/node fencing, idempotent replay, stale serial rejection,
authoritative answers after an apply, and a real reload followed by an injected
failure and verified restoration. It does not qualify public DNS, secondaries,
DNSSEC signing, or production service configuration.

The endpoint `POST /v1/dns/zones/{id}/apply-bound` replaces the complete
managed record set. Supply an Idempotency-Key and `expected_serial` with
`records`. The caller needs DNS management permission for the owning tenant.
The zone must already be bound to an eligible tenant node. Ordinary record
mutation endpoints remain fenced for bound zones.

The agent requires an existing canonical managed zone file, a loopback
authoritative endpoint, and an explicit `FUSIONPANEL_DNS_BOUND_RNDC_CONF`.
The checkzone and rndc executable paths can be configured through
`FUSIONPANEL_DNS_BOUND_CHECKZONE` and `FUSIONPANEL_DNS_BOUND_RNDC`.
The agent verifies the previous serial and file before staging, validates
the new file, reloads BIND and verifies the new serial. On reload or
verification failure it restores the prior file and verifies the prior
serial. A retained `.fp-rollback` or `.fp-lock` requires operator
reconciliation after a crash or unverified recovery. The control plane retains
the desired state and marks a failed operation as failed for reconciliation.
File ownership and mode must be preservable by the agent. Extended attributes,
ACLs and SELinux labels are not qualified by this fixture.
