# Sprint 22 Plan — Advanced TLS, Caching & Edge Controls

- **Status** · Planned / Ready for kickoff · 7 December 2026
- **Integration branch** · `sprint-22` from `master`
- **Related references** · [SPRINTS_21_30_PLAN.md](SPRINTS_21_30_PLAN.md) · [SPRINTS.md](SPRINTS.md) · [HOST-07](features/host-07.md) · [HOST-08](features/host-08.md) · [HOST-09](features/host-09.md) · [HOST-10](features/host-10.md) · [HOST-17](features/host-17.md)

Part of the [Sprints 21–30 delivery plan](SPRINTS_21_30_PLAN.md).

## Goal

An operator can issue DNS-01 wildcard TLS certificates, configure canonical HTTP→HTTPS and apex/www redirects with HSTS policies, toggle FastCGI and Redis caching per site, and trigger CDN cache purge hooks from the panel.

## Starting point and kickoff

- `modules/hosting/src/` already contains initial domain primitives: `wildcard_cert.rs`, `fastcgi_cache.rs`, `acme.rs`, `vhost.rs`, and `managed_site.rs`.
- `integration/hosting/src/acme.rs` and `crates/agent/src/acme.rs` provide the Sprint 4 HTTP-01 ACME flow against Pebble.
- Confirm availability of a disposable Pebble ACME server + DNS-01 mock/BIND9 fixture, Nginx, and Redis container before sprint-close qualification.

## Work items and branch ownership

All branches below start from `sprint-22` and all PRs target `sprint-22`.

| Work item | Branch and scope | Prerequisite | Estimate |
| --- | --- | --- | --- |
| 22.1 · Wildcard TLS & DNS-01 ACME Driver | `feat/sprint-22-wildcard-tls` | Kickoff | 4 |
| 22.2 · Redirects, HSTS, FastCGI/Redis Cache & CDN Hooks | `feat/sprint-22-cache-redirects` | Kickoff | 4 |
| 22.3 · Edge & TLS Controls UI | `feat/sprint-22-edge-ui` | 22.1 and 22.2 API DTOs merged | 2 |
| 22.4 · Edge, Wildcard & Cache E2E Fixture | `test/sprint-22-edge-e2e` | 22.1–22.3 merged | 3 |

### 22.1 · Wildcard TLS & DNS-01 ACME Driver

**Write paths:** `crates/api/src/websites.rs`, `crates/control-store/src/tls.rs`, `crates/agent-protocol/src/`, `crates/agent/src/acme.rs`, `integration/hosting/src/acme.rs`, and `modules/hosting/src/wildcard_cert.rs`.

- Add DNS-01 challenge provider configuration (local authoritative DNS / BIND9 / PowerDNS / webhook DNS-01 solver) with encrypted provider credentials and secret redaction.
- Support `*.example.com` + apex SAN wildcard certificate issuance, renewal scheduling, and atomic Nginx SSL reload.
- **Unit acceptance:** wildcard domain validation, DNS-01 TXT record lifecycle, credential redaction, and failed-challenge non-destructive rollback. Run:
  `CARGO_BUILD_JOBS=2 cargo test --locked --offline -p fusionpanel-api -p fusionpanel-control-store`
  `CARGO_BUILD_JOBS=2 cargo test --locked --offline --manifest-path crates/agent/Cargo.toml acme`

### 22.2 · Redirects, HSTS, FastCGI/Redis Cache & CDN Hooks

**Write paths:** `crates/api/src/websites.rs`, `crates/control-store/src/websites.rs`, `crates/agent/src/`, and `modules/hosting/src/`.

- Add per-site edge policy fields: HTTP→HTTPS redirect (`301`/`308`), canonical host redirect (`www` ↔ apex), HSTS (`max-age`, `includeSubDomains`, `preload` opt-in), FastCGI cache toggle/TTL/purge, Redis page/object cache toggle/purge, and configurable CDN purge webhook/API connector.
- Render validated Nginx server/location blocks with `nginx -t` pre-flight and rollback on syntax error.
- **Unit acceptance:** Nginx config rendering for HSTS/redirects/FastCGI cache, cache purge execution, CDN hook signing/retry, and tenant isolation (`403`). Run:
  `CARGO_BUILD_JOBS=2 cargo test --locked --offline --manifest-path modules/hosting/Cargo.toml`

### 22.3 · Edge & TLS Controls UI

**Write paths:** `frontend/src/views/Websites/`, `frontend/src/api/`, `frontend/src/types/`, and `frontend/src/__tests__/`.

- Add Wildcard TLS (DNS-01) issuance controls, Redirect & HSTS policy toggles, FastCGI/Redis cache status + `Purge Cache` action, and CDN hook configuration to the Website detail view.
- **Unit acceptance:** HSTS/redirect validation warnings, cache purge feedback states, and read-only role gating. From `frontend/`, run:
  `CI=true npm test -- --runInBand`

### 22.4 · Edge, Wildcard & Cache E2E Fixture

**Write paths:** `tests/e2e/hosting/`.

- Wire Pebble ACME + disposable DNS-01 responder + Nginx + Redis + mock CDN purge receiver.
- Verify wildcard cert issuance, `301`/`308` redirect + `Strict-Transport-Security` header, cache HIT/MISS/PURGE headers, and CDN purge webhook delivery.

## Sprint integration and release gate

1. Advance 22.1 and 22.2 in parallel on `sprint-22`, then 22.3 and 22.4.
2. **Release gate:** Issue a wildcard cert against a disposable DNS fixture, verify HSTS/redirect headers and cache hit/purge behavior end-to-end, then open `sprint-22` → `master`.
