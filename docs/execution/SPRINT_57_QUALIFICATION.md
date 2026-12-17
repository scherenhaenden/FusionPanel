# Sprint 57 Qualification — Managed Redis/Valkey Sentinel & NATS/RabbitMQ Brokers (`v2.4`)

- **Scope**: Implements Sentinel/Quorum managed broker provisioning (`managed_brokers`: Redis Sentinel, Valkey Sentinel, NATS JetStream, RabbitMQ Quorum), SHA-256 hashed ACL rules (`broker_acl_rules`), and memory/eviction telemetry alerts (`broker_telemetry_samples`) in `crates/control-store/src/brokers.rs` and `crates/api/src/brokers.rs`.
- **Schema**: `user_version = 29` in `crates/control-store/src/lib.rs`.
- **API Endpoints**:
  - `GET / POST /v1/brokers`
  - `POST /v1/brokers/{id}/acls`
  - `POST /v1/brokers/{id}/telemetry`
- **Verification**:
  - `fusionpanel-control-store` unit tests (`brokers::tests::managed_broker_acl_and_eviction_alerts_work`).
  - `fusionpanel-api` router tests (`brokers::tests::broker_routes_issue_acls_and_trigger_eviction_alerts`).
