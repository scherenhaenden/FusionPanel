# Sprint 64 Qualification — Developer Portal, Marketplace & Offline-Capable PWA

- **Scope**: Implements the Developer Portal Marketplace catalog (`portal_marketplace_items`), custom-domain offline-capable PWA manifest configuration (`pwa_manifests`), and Web Push notification subscriptions (`push_subscriptions`) in `crates/control-store/src/dev_portal.rs` and `crates/api/src/dev_portal.rs`.
- **Schema**: `user_version = 36` in `crates/control-store/src/lib.rs`.
- **API Endpoints**:
  - `GET / POST /v1/portal/marketplace`
  - `PUT /v1/portal/pwa-manifest`
  - `POST /v1/portal/push-subscriptions`
- **Verification**:
  - Unit tests in `fusionpanel-control-store` covering catalog publishing, custom-domain PWA manifest upserts, push notification subscription registration, and tenant isolation.
  - Router integration test in `fusionpanel-api` exercising `GET/POST /v1/portal/marketplace`, `PUT /v1/portal/pwa-manifest`, and `POST /v1/portal/push-subscriptions`.
