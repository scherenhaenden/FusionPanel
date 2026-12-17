# Sprint 80 Qualification — Autonomous FinOps/GPU Capacity Marketplace & Phase H Gate (`v3.6`)

- **Scope**: Implements `v3.6` Autonomous FinOps/GPU Capacity Marketplace in `crates/control-store/src/capacity_market.rs` and `crates/api/src/capacity_market.rs`:
  - Idle GPU/compute capacity listing publication (`CapacityListing`, `NewCapacityListingSpec`, `publish_idle_capacity`).
  - Capacity reservation bid matching (`CapacityReservationBid`, `match_capacity_bid`) enforcing ask-price floor, oversubscription/exhaustion rejection, and automatic `"open"` -> `"exhausted"` transition.
  - Tenant-isolated capacity listing queries (`list_capacity_listings`).
- **Schema**: `user_version = 52` in `crates/control-store/src/lib.rs` (`capacity_listings`, `capacity_bids`).
- **API Endpoints** (`Permission::SiteCreate`):
  - `GET /v1/marketplace/capacity`
  - `POST /v1/marketplace/capacity`
  - `POST /v1/marketplace/capacity/{id}/bid`
- **Phase H Gate (`v3.6`, Sprint 80)**:
  - Price/capacity matching and ask-price floor enforcement verified via unit and API router tests.
  - Oversubscription and exhausted-listing rejection verified.
  - Tenant isolation enforced across listings and bid matching.
