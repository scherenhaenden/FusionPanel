# Sprint 65 Qualification — Multi-Organization Federation & Phase E Gate (`v2.9`)

- **Scope**: Implements multi-organization federation with cross-org RBAC delegations (`org_delegations`), shared VPC/database resource links (`cross_org_links`), and consolidated parent-org billing invoices (`consolidated_invoices`) in `crates/control-store/src/federation.rs` and `crates/api/src/federation.rs`.
- **Schema**: `user_version = 37` in `crates/control-store/src/lib.rs`.
- **API Endpoints**:
  - `GET / POST /v1/federation/delegations`
  - `POST /v1/federation/delegations/{id}/revoke`
  - `POST /v1/federation/links`
  - `POST /v1/federation/invoices`
- **Phase E Gate (`v2.9`, Sprints 61–65)**:
  - Sprint 61: Multi-region active-active control plane & Raft/CRDT metadata replication.
  - Sprint 62: Sovereign & air-gapped deployment mode.
  - Sprint 63: FinOps cost attribution, showback & right-sizing engine.
  - Sprint 64: Enterprise SSO, SCIM 2.0 provisioning & hardware WebAuthn.
  - Sprint 65: Multi-organization federation, cross-org RBAC delegation, shared VPC/DB links & consolidated billing.
