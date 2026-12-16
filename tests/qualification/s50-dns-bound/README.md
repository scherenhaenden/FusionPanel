# Bound DNS probe qualification

A system administrator assigns an unowned registered node to a tenant with
`POST /v1/nodes/{id}/tenant`, then binds an existing ready zone with
`PUT /v1/dns/zones/{id}/node-binding` and a JSON `node_id`.
The binding is immutable and requires an eligible, non-revoked node belonging
to the same tenant. The existing `POST /v1/dns/zones/{id}/probe` uses that
binding for a targeted, idempotent job. Bound zones reject mutation requests,
including DKIM updates, until a separately qualified targeted-write flow exists.

Binding requires all previous legacy write jobs to have succeeded. The
transaction checks the shared SQLite job table to prevent binding over pending
or unknown writes. A missing job or failed write blocks binding and requires
operator reconciliation. Node reassignment cannot invalidate an existing binding.
Unbound zones retain their existing legacy behavior and its targeting limitations.

The hosted test imports a ready synthetic zone into disposable SQLite, runs
authoritative BIND on loopback, and exercises actual API and agent processes.
It checks authorization, foreign node rejection, idempotency, persistent binding
after API restart, rejection of bound-zone writes, real DNS changes and stored
probe results. This does not qualify public DNS, DNSSEC validation through the
API, or write provisioning. No host DNS service is modified.
