# Sprint 51 Qualification — Anycast DNS, Geo-Steering & Health-Checked Failover (`v2.1`)

- **Scope**: Implements Geo-DNS routing policies (`geo_dns_policies`), POP health probes (`pop_health_probes`), deterministic Geo/country steering, latency-threshold enforcement, and automatic weighted failover (`crates/control-store/src/geo_dns.rs`, `crates/api/src/geo_dns.rs`).
- **Schema**: `user_version = 23` in `crates/control-store/src/lib.rs`.
- **API Endpoints**:
  - `GET / POST /v1/dns/geo-policies`
  - `GET / POST /v1/dns/pops/probes`
  - `POST /v1/dns/geo-resolve`
- **Verification**:
  - `fusionpanel-control-store` unit tests (`geo_dns::tests::geo_dns_routes_by_region_and_fails_over_when_pop_unhealthy` + 58 existing tests).
  - `fusionpanel-api` router tests (`geo_dns::tests::geo_dns_routes_enforce_auth_and_automatic_pop_failover`).
