# Sprint 85 Qualification — Enterprise Billing Engine v2 & Phase I Gate (`v3.9`)

- **Scope**: Implements Enterprise Billing Engine v2 (usage-based rating, tiered commitments, and commitment draw-down) in `crates/control-store/src/billing_v2.rs` and `crates/api/src/billing_v2.rs`:
  - Usage metric kinds (`UsageMetricKind`: `InferenceTokens`, `StorageIops`, `EgressGb`, `CpuSeconds`).
  - Tiered commitment contracts (`BillingCommitment`, `create_billing_commitment`) with `committed_cents`, `remaining_cents`, and `tier_discount_pct`.
  - Usage rating & invoicing (`UsageRatingInvoice`, `rate_usage_and_invoice`, `list_billing_v2_invoices`) with volume-tiered + commitment discounts (`compute_tiered_discount_pct`) and atomic commitment draw-down.
- **Schema**: `user_version = 57` in `crates/control-store/src/lib.rs` (`billing_commitments_v2`, `billing_usage_invoices_v2`).
- **API Endpoints** (`Permission::TenantManageUsers`):
  - `POST /v1/billing-v2/commitments`
  - `POST /v1/billing-v2/rate`
  - `GET /v1/billing-v2/rate`
- **Phase I Gate (`v3.9`)**:
  - Tiered discount calculation verified across volume thresholds and commitment tiers.
  - Commitment draw-down and overflow to `payable_cents` verified.
  - Strict tenant isolation enforced for commitments and usage invoices.
