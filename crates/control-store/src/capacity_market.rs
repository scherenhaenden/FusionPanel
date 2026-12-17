#![forbid(unsafe_code)]

use crate::{ControlStore, StoreError};
use rusqlite::{params, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NewCapacityListingSpec {
    pub tenant_id: Uuid,
    pub node_id: String,
    pub gpu_model: String,
    pub total_units: u32,
    pub price_cents_per_unit_hour: i64,
    pub region: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CapacityListing {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub node_id: String,
    pub gpu_model: String,
    pub total_units: u32,
    pub available_units: u32,
    pub price_cents_per_unit_hour: i64,
    pub region: String,
    pub status: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CapacityReservationBid {
    pub id: Uuid,
    pub listing_id: Uuid,
    pub tenant_id: Uuid,
    pub requested_units: u32,
    pub max_price_cents_per_unit_hour: i64,
    pub matched_price_cents_per_unit_hour: i64,
    pub total_cost_cents_per_hour: i64,
    pub status: String,
    pub created_at: String,
}

fn parse_uuid_col(col: usize, raw: String) -> Result<Uuid, rusqlite::Error> {
    Uuid::parse_str(&raw).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(col, rusqlite::types::Type::Text, Box::new(e))
    })
}

fn row_to_listing(row: &Row<'_>) -> Result<CapacityListing, rusqlite::Error> {
    Ok(CapacityListing {
        id: parse_uuid_col(0, row.get(0)?)?,
        tenant_id: parse_uuid_col(1, row.get(1)?)?,
        node_id: row.get(2)?,
        gpu_model: row.get(3)?,
        total_units: row.get(4)?,
        available_units: row.get(5)?,
        price_cents_per_unit_hour: row.get(6)?,
        region: row.get(7)?,
        status: row.get(8)?,
        created_at: row.get(9)?,
        updated_at: row.get(10)?,
    })
}

fn row_to_bid(row: &Row<'_>) -> Result<CapacityReservationBid, rusqlite::Error> {
    Ok(CapacityReservationBid {
        id: parse_uuid_col(0, row.get(0)?)?,
        listing_id: parse_uuid_col(1, row.get(1)?)?,
        tenant_id: parse_uuid_col(2, row.get(2)?)?,
        requested_units: row.get(3)?,
        max_price_cents_per_unit_hour: row.get(4)?,
        matched_price_cents_per_unit_hour: row.get(5)?,
        total_cost_cents_per_hour: row.get(6)?,
        status: row.get(7)?,
        created_at: row.get(8)?,
    })
}

impl ControlStore {
    pub fn publish_idle_capacity(
        &self,
        spec: NewCapacityListingSpec,
        now: &str,
    ) -> Result<CapacityListing, StoreError> {
        let node_id = spec.node_id.trim();
        let gpu_model = spec.gpu_model.trim();
        let region = spec.region.trim();
        if node_id.is_empty()
            || gpu_model.is_empty()
            || region.is_empty()
            || spec.total_units == 0
            || spec.price_cents_per_unit_hour <= 0
        {
            return Err(StoreError::Parse(
                "invalid capacity listing specification".to_string(),
            ));
        }

        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO capacity_listings (
                id, tenant_id, node_id, gpu_model, total_units, available_units,
                price_cents_per_unit_hour, region, status, created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?5, ?6, ?7, 'open', ?8, ?8)",
            params![
                id.to_string(),
                spec.tenant_id.to_string(),
                node_id,
                gpu_model,
                spec.total_units,
                spec.price_cents_per_unit_hour,
                region,
                now,
            ],
        )?;
        self.conn
            .query_row(
                "SELECT id, tenant_id, node_id, gpu_model, total_units, available_units,
                        price_cents_per_unit_hour, region, status, created_at, updated_at
                 FROM capacity_listings WHERE id = ?1",
                params![id.to_string()],
                row_to_listing,
            )
            .map_err(StoreError::from)
    }

    pub fn list_capacity_listings(
        &self,
        tenant_id: Uuid,
    ) -> Result<Vec<CapacityListing>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, tenant_id, node_id, gpu_model, total_units, available_units,
                    price_cents_per_unit_hour, region, status, created_at, updated_at
             FROM capacity_listings WHERE tenant_id = ?1 ORDER BY created_at DESC, id ASC",
        )?;
        let rows = stmt.query_map(params![tenant_id.to_string()], row_to_listing)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }

    pub fn match_capacity_bid(
        &self,
        tenant_id: Uuid,
        listing_id: Uuid,
        requested_units: u32,
        max_price_cents_per_unit_hour: i64,
        now: &str,
    ) -> Result<(CapacityReservationBid, CapacityListing), StoreError> {
        if requested_units == 0 || max_price_cents_per_unit_hour <= 0 {
            return Err(StoreError::Parse(
                "invalid capacity reservation bid".to_string(),
            ));
        }

        let listing = self
            .conn
            .query_row(
                "SELECT id, tenant_id, node_id, gpu_model, total_units, available_units,
                        price_cents_per_unit_hour, region, status, created_at, updated_at
                 FROM capacity_listings WHERE tenant_id = ?1 AND id = ?2",
                params![tenant_id.to_string(), listing_id.to_string()],
                row_to_listing,
            )
            .optional()?
            .ok_or(StoreError::NotFound(listing_id))?;

        if listing.available_units == 0 || requested_units > listing.available_units {
            return Err(StoreError::Parse(
                "insufficient available capacity units".to_string(),
            ));
        }

        if max_price_cents_per_unit_hour < listing.price_cents_per_unit_hour {
            return Err(StoreError::Parse(
                "bid price below listing ask price".to_string(),
            ));
        }

        let next_available = listing.available_units - requested_units;
        let next_status = if next_available == 0 {
            "exhausted"
        } else {
            "open"
        };
        let matched_price = listing.price_cents_per_unit_hour;
        let total_cost = matched_price
            .checked_mul(i64::from(requested_units))
            .ok_or_else(|| StoreError::Parse("capacity cost overflow".to_string()))?;

        self.conn.execute(
            "UPDATE capacity_listings
             SET available_units = ?3, status = ?4, updated_at = ?5
             WHERE tenant_id = ?1 AND id = ?2",
            params![
                tenant_id.to_string(),
                listing_id.to_string(),
                next_available,
                next_status,
                now,
            ],
        )?;

        let bid_id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO capacity_bids (
                id, listing_id, tenant_id, requested_units, max_price_cents_per_unit_hour,
                matched_price_cents_per_unit_hour, total_cost_cents_per_hour, status, created_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'matched', ?8)",
            params![
                bid_id.to_string(),
                listing_id.to_string(),
                tenant_id.to_string(),
                requested_units,
                max_price_cents_per_unit_hour,
                matched_price,
                total_cost,
                now,
            ],
        )?;

        let bid = self.conn.query_row(
            "SELECT id, listing_id, tenant_id, requested_units, max_price_cents_per_unit_hour,
                    matched_price_cents_per_unit_hour, total_cost_cents_per_hour, status, created_at
             FROM capacity_bids WHERE id = ?1",
            params![bid_id.to_string()],
            row_to_bid,
        )?;
        let updated_listing = self.conn.query_row(
            "SELECT id, tenant_id, node_id, gpu_model, total_units, available_units,
                    price_cents_per_unit_hour, region, status, created_at, updated_at
             FROM capacity_listings WHERE id = ?1",
            params![listing_id.to_string()],
            row_to_listing,
        )?;
        Ok((bid, updated_listing))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capacity_market_matches_bids_and_rejects_underpriced_bids() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant = Uuid::new_v4();

        let listing = store
            .publish_idle_capacity(
                NewCapacityListingSpec {
                    tenant_id: tenant,
                    node_id: "gpu-node-01".to_string(),
                    gpu_model: "H100-80GB".to_string(),
                    total_units: 8,
                    price_cents_per_unit_hour: 250,
                    region: "eu-central-1".to_string(),
                },
                "2026-12-17T18:00:00Z",
            )
            .unwrap();
        assert_eq!(listing.available_units, 8);
        assert_eq!(listing.status, "open");

        // Underpriced bid must be rejected without mutating available units
        let low_bid = store.match_capacity_bid(tenant, listing.id, 2, 200, "2026-12-17T18:01:00Z");
        assert!(matches!(low_bid, Err(StoreError::Parse(_))));

        // Matching bid clears at listing ask price and deducts units
        let (bid, updated) = store
            .match_capacity_bid(tenant, listing.id, 3, 300, "2026-12-17T18:02:00Z")
            .unwrap();
        assert_eq!(bid.matched_price_cents_per_unit_hour, 250);
        assert_eq!(bid.total_cost_cents_per_hour, 750);
        assert_eq!(bid.status, "matched");
        assert_eq!(updated.available_units, 5);
        assert_eq!(updated.status, "open");
    }

    #[test]
    fn capacity_market_rejects_oversubscription_and_exhaustion() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant = Uuid::new_v4();

        let listing = store
            .publish_idle_capacity(
                NewCapacityListingSpec {
                    tenant_id: tenant,
                    node_id: "gpu-node-02".to_string(),
                    gpu_model: "A100-80GB".to_string(),
                    total_units: 4,
                    price_cents_per_unit_hour: 150,
                    region: "us-east-1".to_string(),
                },
                "2026-12-17T18:00:00Z",
            )
            .unwrap();

        // Oversubscription rejected
        let oversub = store.match_capacity_bid(tenant, listing.id, 5, 200, "2026-12-17T18:01:00Z");
        assert!(matches!(oversub, Err(StoreError::Parse(_))));

        // Exact exhaustion transitions listing to 'exhausted'
        let (_bid, exhausted) = store
            .match_capacity_bid(tenant, listing.id, 4, 200, "2026-12-17T18:02:00Z")
            .unwrap();
        assert_eq!(exhausted.available_units, 0);
        assert_eq!(exhausted.status, "exhausted");

        // Subsequent bid on exhausted listing rejected
        let after = store.match_capacity_bid(tenant, listing.id, 1, 200, "2026-12-17T18:03:00Z");
        assert!(matches!(after, Err(StoreError::Parse(_))));
    }

    #[test]
    fn capacity_market_enforces_tenant_isolation() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant_a = Uuid::new_v4();
        let tenant_b = Uuid::new_v4();

        let listing = store
            .publish_idle_capacity(
                NewCapacityListingSpec {
                    tenant_id: tenant_a,
                    node_id: "gpu-node-03".to_string(),
                    gpu_model: "L40S".to_string(),
                    total_units: 4,
                    price_cents_per_unit_hour: 120,
                    region: "eu-west-1".to_string(),
                },
                "2026-12-17T18:00:00Z",
            )
            .unwrap();

        assert_eq!(store.list_capacity_listings(tenant_a).unwrap().len(), 1);
        assert!(store.list_capacity_listings(tenant_b).unwrap().is_empty());

        let cross_tenant_bid =
            store.match_capacity_bid(tenant_b, listing.id, 1, 200, "2026-12-17T18:01:00Z");
        assert!(matches!(cross_tenant_bid, Err(StoreError::NotFound(_))));
    }
}
