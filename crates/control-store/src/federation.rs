#![forbid(unsafe_code)]

use crate::{ControlStore, StoreError};
use rusqlite::{params, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NewOrgRbacDelegationSpec {
    pub parent_org_id: Uuid,
    pub child_org_id: Uuid,
    pub role: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct OrgRbacDelegation {
    pub id: Uuid,
    pub parent_org_id: Uuid,
    pub child_org_id: Uuid,
    pub role: String,
    pub active: bool,
    pub created_at: String,
    pub revoked_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NewCrossOrgResourceLinkSpec {
    pub owner_org_id: Uuid,
    pub target_org_id: Uuid,
    pub resource_kind: String,
    pub resource_id: String,
    pub access_mode: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CrossOrgResourceLink {
    pub id: Uuid,
    pub owner_org_id: Uuid,
    pub target_org_id: Uuid,
    pub resource_kind: String,
    pub resource_id: String,
    pub access_mode: String,
    pub active: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NewConsolidatedOrgInvoiceSpec {
    pub parent_org_id: Uuid,
    pub billing_period: String,
    pub child_org_ids: Vec<Uuid>,
    pub total_amount_cents: u64,
    pub currency: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ConsolidatedOrgInvoice {
    pub id: Uuid,
    pub parent_org_id: Uuid,
    pub billing_period: String,
    pub child_org_ids: Vec<Uuid>,
    pub total_amount_cents: u64,
    pub currency: String,
    pub status: String,
    pub issued_at: String,
}

fn parse_uuid_col(col: usize, s: String) -> Result<Uuid, rusqlite::Error> {
    Uuid::parse_str(&s).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(col, rusqlite::types::Type::Text, Box::new(e))
    })
}

fn row_to_delegation(row: &Row<'_>) -> Result<OrgRbacDelegation, rusqlite::Error> {
    let id_str: String = row.get(0)?;
    let parent_str: String = row.get(1)?;
    let child_str: String = row.get(2)?;
    let active_int: i64 = row.get(4)?;
    Ok(OrgRbacDelegation {
        id: parse_uuid_col(0, id_str)?,
        parent_org_id: parse_uuid_col(1, parent_str)?,
        child_org_id: parse_uuid_col(2, child_str)?,
        role: row.get(3)?,
        active: active_int != 0,
        created_at: row.get(5)?,
        revoked_at: row.get(6)?,
    })
}

fn row_to_link(row: &Row<'_>) -> Result<CrossOrgResourceLink, rusqlite::Error> {
    let id_str: String = row.get(0)?;
    let owner_str: String = row.get(1)?;
    let target_str: String = row.get(2)?;
    let active_int: i64 = row.get(6)?;
    Ok(CrossOrgResourceLink {
        id: parse_uuid_col(0, id_str)?,
        owner_org_id: parse_uuid_col(1, owner_str)?,
        target_org_id: parse_uuid_col(2, target_str)?,
        resource_kind: row.get(3)?,
        resource_id: row.get(4)?,
        access_mode: row.get(5)?,
        active: active_int != 0,
        created_at: row.get(7)?,
    })
}

fn row_to_invoice(row: &Row<'_>) -> Result<ConsolidatedOrgInvoice, rusqlite::Error> {
    let id_str: String = row.get(0)?;
    let parent_str: String = row.get(1)?;
    let child_json: String = row.get(3)?;
    let amount_i64: i64 = row.get(4)?;
    let child_org_ids: Vec<Uuid> = serde_json::from_str(&child_json).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(3, rusqlite::types::Type::Text, Box::new(e))
    })?;
    let total_amount_cents = u64::try_from(amount_i64).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(4, rusqlite::types::Type::Integer, Box::new(e))
    })?;
    Ok(ConsolidatedOrgInvoice {
        id: parse_uuid_col(0, id_str)?,
        parent_org_id: parse_uuid_col(1, parent_str)?,
        billing_period: row.get(2)?,
        child_org_ids,
        total_amount_cents,
        currency: row.get(5)?,
        status: row.get(6)?,
        issued_at: row.get(7)?,
    })
}

impl ControlStore {
    pub fn grant_org_delegation(
        &self,
        spec: NewOrgRbacDelegationSpec,
        now: &str,
    ) -> Result<OrgRbacDelegation, StoreError> {
        let role = spec.role.trim().to_ascii_lowercase();
        if spec.parent_org_id == spec.child_org_id || role.is_empty() {
            return Err(StoreError::Parse(
                "invalid organization RBAC delegation specification".to_string(),
            ));
        }

        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO org_delegations (
                id, parent_org_id, child_org_id, role, active, created_at, revoked_at
             ) VALUES (?1, ?2, ?3, ?4, 1, ?5, NULL)",
            params![
                id.to_string(),
                spec.parent_org_id.to_string(),
                spec.child_org_id.to_string(),
                role,
                now,
            ],
        )?;
        self.conn
            .query_row(
                "SELECT id, parent_org_id, child_org_id, role, active, created_at, revoked_at
                 FROM org_delegations WHERE id = ?1",
                params![id.to_string()],
                row_to_delegation,
            )
            .map_err(StoreError::from)
    }

    pub fn list_org_delegations(&self, org_id: Uuid) -> Result<Vec<OrgRbacDelegation>, StoreError> {
        let org_str = org_id.to_string();
        let mut stmt = self.conn.prepare(
            "SELECT id, parent_org_id, child_org_id, role, active, created_at, revoked_at
             FROM org_delegations
             WHERE parent_org_id = ?1 OR child_org_id = ?1
             ORDER BY created_at ASC, id ASC",
        )?;
        let rows = stmt.query_map(params![org_str], row_to_delegation)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }

    pub fn revoke_org_delegation(
        &self,
        parent_org_id: Uuid,
        delegation_id: Uuid,
        now: &str,
    ) -> Result<OrgRbacDelegation, StoreError> {
        let existing = self
            .conn
            .query_row(
                "SELECT id, parent_org_id, child_org_id, role, active, created_at, revoked_at
                 FROM org_delegations WHERE id = ?1 AND parent_org_id = ?2",
                params![delegation_id.to_string(), parent_org_id.to_string()],
                row_to_delegation,
            )
            .optional()?
            .ok_or(StoreError::NotFound(delegation_id))?;

        if !existing.active {
            return Ok(existing);
        }

        self.conn.execute(
            "UPDATE org_delegations
             SET active = 0, revoked_at = ?3
             WHERE id = ?1 AND parent_org_id = ?2",
            params![delegation_id.to_string(), parent_org_id.to_string(), now],
        )?;

        self.conn
            .query_row(
                "SELECT id, parent_org_id, child_org_id, role, active, created_at, revoked_at
                 FROM org_delegations WHERE id = ?1",
                params![delegation_id.to_string()],
                row_to_delegation,
            )
            .map_err(StoreError::from)
    }

    pub fn create_cross_org_link(
        &self,
        spec: NewCrossOrgResourceLinkSpec,
        now: &str,
    ) -> Result<CrossOrgResourceLink, StoreError> {
        let resource_kind = spec.resource_kind.trim().to_ascii_lowercase();
        let resource_id = spec.resource_id.trim();
        let access_mode = spec.access_mode.trim().to_ascii_lowercase();
        if spec.owner_org_id == spec.target_org_id
            || resource_kind.is_empty()
            || resource_id.is_empty()
            || access_mode.is_empty()
        {
            return Err(StoreError::Parse(
                "invalid cross-organization resource link specification".to_string(),
            ));
        }

        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO cross_org_links (
                id, owner_org_id, target_org_id, resource_kind, resource_id, access_mode, active, created_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1, ?7)",
            params![
                id.to_string(),
                spec.owner_org_id.to_string(),
                spec.target_org_id.to_string(),
                resource_kind,
                resource_id,
                access_mode,
                now,
            ],
        )?;
        self.conn
            .query_row(
                "SELECT id, owner_org_id, target_org_id, resource_kind, resource_id, access_mode, active, created_at
                 FROM cross_org_links WHERE id = ?1",
                params![id.to_string()],
                row_to_link,
            )
            .map_err(StoreError::from)
    }

    pub fn list_cross_org_links(
        &self,
        org_id: Uuid,
    ) -> Result<Vec<CrossOrgResourceLink>, StoreError> {
        let org_str = org_id.to_string();
        let mut stmt = self.conn.prepare(
            "SELECT id, owner_org_id, target_org_id, resource_kind, resource_id, access_mode, active, created_at
             FROM cross_org_links
             WHERE owner_org_id = ?1 OR target_org_id = ?1
             ORDER BY created_at ASC, id ASC",
        )?;
        let rows = stmt.query_map(params![org_str], row_to_link)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }

    pub fn issue_consolidated_invoice(
        &self,
        spec: NewConsolidatedOrgInvoiceSpec,
        now: &str,
    ) -> Result<ConsolidatedOrgInvoice, StoreError> {
        let billing_period = spec.billing_period.trim();
        let currency = spec.currency.trim().to_ascii_uppercase();
        if billing_period.is_empty()
            || currency.is_empty()
            || spec.child_org_ids.is_empty()
            || spec.child_org_ids.contains(&spec.parent_org_id)
        {
            return Err(StoreError::Parse(
                "invalid consolidated invoice specification".to_string(),
            ));
        }

        let amount_i64 = i64::try_from(spec.total_amount_cents)
            .map_err(|_| StoreError::Parse("invoice amount exceeds i64 range".to_string()))?;
        let child_json = serde_json::to_string(&spec.child_org_ids)
            .map_err(|e| StoreError::Parse(format!("failed to serialize child orgs: {e}")))?;

        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO consolidated_invoices (
                id, parent_org_id, billing_period, child_org_ids_json, total_amount_cents,
                currency, status, issued_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'issued', ?7)",
            params![
                id.to_string(),
                spec.parent_org_id.to_string(),
                billing_period,
                child_json,
                amount_i64,
                currency,
                now,
            ],
        )?;
        self.conn
            .query_row(
                "SELECT id, parent_org_id, billing_period, child_org_ids_json, total_amount_cents,
                        currency, status, issued_at
                 FROM consolidated_invoices WHERE id = ?1",
                params![id.to_string()],
                row_to_invoice,
            )
            .map_err(StoreError::from)
    }

    pub fn list_consolidated_invoices(
        &self,
        parent_org_id: Uuid,
    ) -> Result<Vec<ConsolidatedOrgInvoice>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, parent_org_id, billing_period, child_org_ids_json, total_amount_cents,
                    currency, status, issued_at
             FROM consolidated_invoices
             WHERE parent_org_id = ?1
             ORDER BY issued_at ASC, id ASC",
        )?;
        let rows = stmt.query_map(params![parent_org_id.to_string()], row_to_invoice)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn federation_cross_org_rbac_delegation_and_revocation_isolation() {
        let store = ControlStore::new_in_memory().unwrap();
        let parent_org = Uuid::new_v4();
        let child_org = Uuid::new_v4();
        let other_org = Uuid::new_v4();

        let delegation = store
            .grant_org_delegation(
                NewOrgRbacDelegationSpec {
                    parent_org_id: parent_org,
                    child_org_id: child_org,
                    role: "Org_Admin".to_string(),
                },
                "2026-12-17T17:00:00Z",
            )
            .unwrap();
        assert_eq!(delegation.role, "org_admin");
        assert!(delegation.active);
        assert!(delegation.revoked_at.is_none());

        assert_eq!(store.list_org_delegations(parent_org).unwrap().len(), 1);
        assert_eq!(store.list_org_delegations(child_org).unwrap().len(), 1);
        assert!(store.list_org_delegations(other_org).unwrap().is_empty());

        // Unrelated org cannot revoke parent_org's delegation
        assert!(store
            .revoke_org_delegation(other_org, delegation.id, "2026-12-17T17:01:00Z")
            .is_err());

        // Child org cannot revoke parent_org's delegation
        assert!(store
            .revoke_org_delegation(child_org, delegation.id, "2026-12-17T17:01:00Z")
            .is_err());

        // Parent org revokes delegation
        let revoked = store
            .revoke_org_delegation(parent_org, delegation.id, "2026-12-17T17:02:00Z")
            .unwrap();
        assert!(!revoked.active);
        assert_eq!(revoked.revoked_at.as_deref(), Some("2026-12-17T17:02:00Z"));
    }

    #[test]
    fn federation_shared_vpc_and_db_links_and_isolation() {
        let store = ControlStore::new_in_memory().unwrap();
        let owner_org = Uuid::new_v4();
        let target_org = Uuid::new_v4();
        let unrelated_org = Uuid::new_v4();

        let vpc_link = store
            .create_cross_org_link(
                NewCrossOrgResourceLinkSpec {
                    owner_org_id: owner_org,
                    target_org_id: target_org,
                    resource_kind: "VPC".to_string(),
                    resource_id: "vpc-prod-eu-1".to_string(),
                    access_mode: "peering".to_string(),
                },
                "2026-12-17T17:05:00Z",
            )
            .unwrap();
        assert_eq!(vpc_link.resource_kind, "vpc");
        assert!(vpc_link.active);

        let db_link = store
            .create_cross_org_link(
                NewCrossOrgResourceLinkSpec {
                    owner_org_id: owner_org,
                    target_org_id: target_org,
                    resource_kind: "database".to_string(),
                    resource_id: "pg-shared-analytics".to_string(),
                    access_mode: "read_only".to_string(),
                },
                "2026-12-17T17:06:00Z",
            )
            .unwrap();
        assert_eq!(db_link.access_mode, "read_only");

        assert_eq!(store.list_cross_org_links(owner_org).unwrap().len(), 2);
        assert_eq!(store.list_cross_org_links(target_org).unwrap().len(), 2);
        assert!(store
            .list_cross_org_links(unrelated_org)
            .unwrap()
            .is_empty());

        // Self-link is rejected
        assert!(store
            .create_cross_org_link(
                NewCrossOrgResourceLinkSpec {
                    owner_org_id: owner_org,
                    target_org_id: owner_org,
                    resource_kind: "vpc".to_string(),
                    resource_id: "vpc-self".to_string(),
                    access_mode: "peering".to_string(),
                },
                "2026-12-17T17:07:00Z",
            )
            .is_err());
    }

    #[test]
    fn federation_consolidated_billing_and_isolation() {
        let store = ControlStore::new_in_memory().unwrap();
        let parent_org = Uuid::new_v4();
        let child_a = Uuid::new_v4();
        let child_b = Uuid::new_v4();
        let other_org = Uuid::new_v4();

        let invoice = store
            .issue_consolidated_invoice(
                NewConsolidatedOrgInvoiceSpec {
                    parent_org_id: parent_org,
                    billing_period: "2026-12".to_string(),
                    child_org_ids: vec![child_a, child_b],
                    total_amount_cents: 149_500,
                    currency: "usd".to_string(),
                },
                "2026-12-17T17:10:00Z",
            )
            .unwrap();
        assert_eq!(invoice.currency, "USD");
        assert_eq!(invoice.status, "issued");
        assert_eq!(invoice.total_amount_cents, 149_500);
        assert_eq!(invoice.child_org_ids, vec![child_a, child_b]);

        assert_eq!(
            store.list_consolidated_invoices(parent_org).unwrap().len(),
            1
        );
        assert!(store
            .list_consolidated_invoices(other_org)
            .unwrap()
            .is_empty());

        // Empty child_org_ids or self-inclusion is rejected
        assert!(store
            .issue_consolidated_invoice(
                NewConsolidatedOrgInvoiceSpec {
                    parent_org_id: parent_org,
                    billing_period: "2026-12".to_string(),
                    child_org_ids: vec![],
                    total_amount_cents: 1000,
                    currency: "USD".to_string(),
                },
                "2026-12-17T17:11:00Z",
            )
            .is_err());
    }
}
