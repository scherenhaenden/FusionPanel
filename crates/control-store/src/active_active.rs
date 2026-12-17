#![forbid(unsafe_code)]

use crate::{ControlStore, StoreError};
use rusqlite::{params, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NewActiveRegionPeerSpec {
    pub tenant_id: Uuid,
    pub region_code: String,
    pub endpoint_url: String,
    pub raft_term: u64,
    pub is_leader: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ActiveRegionPeer {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub region_code: String,
    pub endpoint_url: String,
    pub raft_term: u64,
    pub is_leader: bool,
    pub fenced: bool,
    pub fence_reason: Option<String>,
    pub last_heartbeat_at: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ConsensusWriteFence {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub region_id: Uuid,
    pub resource_key: String,
    pub payload_hash: String,
    pub raft_term: u64,
    pub quorum_acks: u32,
    pub quorum_required: u32,
    pub fenced_rejected: bool,
    pub committed_at: String,
}

fn row_to_peer(row: &Row<'_>) -> Result<ActiveRegionPeer, rusqlite::Error> {
    let id_str: String = row.get(0)?;
    let tenant_str: String = row.get(1)?;
    let is_leader_int: i64 = row.get(5)?;
    let fenced_int: i64 = row.get(6)?;
    Ok(ActiveRegionPeer {
        id: Uuid::parse_str(&id_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
        })?,
        tenant_id: Uuid::parse_str(&tenant_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(e))
        })?,
        region_code: row.get(2)?,
        endpoint_url: row.get(3)?,
        raft_term: row.get(4)?,
        is_leader: is_leader_int != 0,
        fenced: fenced_int != 0,
        fence_reason: row.get(7)?,
        last_heartbeat_at: row.get(8)?,
        created_at: row.get(9)?,
        updated_at: row.get(10)?,
    })
}

fn row_to_write(row: &Row<'_>) -> Result<ConsensusWriteFence, rusqlite::Error> {
    let id_str: String = row.get(0)?;
    let tenant_str: String = row.get(1)?;
    let region_str: String = row.get(2)?;
    let fenced_rejected_int: i64 = row.get(8)?;
    Ok(ConsensusWriteFence {
        id: Uuid::parse_str(&id_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
        })?,
        tenant_id: Uuid::parse_str(&tenant_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(e))
        })?,
        region_id: Uuid::parse_str(&region_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(2, rusqlite::types::Type::Text, Box::new(e))
        })?,
        resource_key: row.get(3)?,
        payload_hash: row.get(4)?,
        raft_term: row.get(5)?,
        quorum_acks: row.get(6)?,
        quorum_required: row.get(7)?,
        fenced_rejected: fenced_rejected_int != 0,
        committed_at: row.get(9)?,
    })
}

impl ControlStore {
    pub fn register_active_region_peer(
        &self,
        spec: NewActiveRegionPeerSpec,
        now: &str,
    ) -> Result<ActiveRegionPeer, StoreError> {
        let region_code = spec.region_code.trim().to_ascii_lowercase();
        let endpoint_url = spec.endpoint_url.trim();
        if region_code.is_empty() || endpoint_url.is_empty() || spec.raft_term == 0 {
            return Err(StoreError::Parse(
                "invalid active-active region peer specification".to_string(),
            ));
        }

        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO active_region_peers (
                id, tenant_id, region_code, endpoint_url, raft_term, is_leader,
                fenced, fence_reason, last_heartbeat_at, created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0, NULL, ?7, ?7, ?7)",
            params![
                id.to_string(),
                spec.tenant_id.to_string(),
                region_code,
                endpoint_url,
                spec.raft_term,
                if spec.is_leader { 1 } else { 0 },
                now,
            ],
        )?;
        self.conn
            .query_row(
                "SELECT id, tenant_id, region_code, endpoint_url, raft_term, is_leader,
                        fenced, fence_reason, last_heartbeat_at, created_at, updated_at
                 FROM active_region_peers WHERE id = ?1",
                params![id.to_string()],
                row_to_peer,
            )
            .map_err(StoreError::from)
    }

    pub fn list_active_region_peers(
        &self,
        tenant_id: Uuid,
    ) -> Result<Vec<ActiveRegionPeer>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, tenant_id, region_code, endpoint_url, raft_term, is_leader,
                    fenced, fence_reason, last_heartbeat_at, created_at, updated_at
             FROM active_region_peers WHERE tenant_id = ?1 ORDER BY region_code ASC",
        )?;
        let rows = stmt.query_map(params![tenant_id.to_string()], row_to_peer)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }

    pub fn commit_active_active_write(
        &self,
        tenant_id: Uuid,
        region_id: Uuid,
        resource_key: &str,
        payload_hash: &str,
        now: &str,
    ) -> Result<ConsensusWriteFence, StoreError> {
        let resource_key = resource_key.trim();
        let payload_hash = payload_hash.trim();
        if resource_key.is_empty() || payload_hash.is_empty() {
            return Err(StoreError::Parse(
                "resource_key and payload_hash must not be empty".to_string(),
            ));
        }

        let peer = self
            .conn
            .query_row(
                "SELECT id, tenant_id, region_code, endpoint_url, raft_term, is_leader,
                        fenced, fence_reason, last_heartbeat_at, created_at, updated_at
                 FROM active_region_peers WHERE tenant_id = ?1 AND id = ?2",
                params![tenant_id.to_string(), region_id.to_string()],
                row_to_peer,
            )
            .optional()?
            .ok_or(StoreError::NotFound(region_id))?;

        let total_peers: u32 = self.conn.query_row(
            "SELECT COUNT(*) FROM active_region_peers WHERE tenant_id = ?1",
            params![tenant_id.to_string()],
            |row| row.get(0),
        )?;
        let healthy_peers: u32 = self.conn.query_row(
            "SELECT COUNT(*) FROM active_region_peers WHERE tenant_id = ?1 AND fenced = 0",
            params![tenant_id.to_string()],
            |row| row.get(0),
        )?;
        let quorum_required = (total_peers / 2) + 1;

        if peer.fenced {
            return Err(StoreError::Parse(format!(
                "write fenced: region {} is fenced due to split-brain",
                peer.region_code
            )));
        }
        if healthy_peers < quorum_required {
            return Err(StoreError::Parse(format!(
                "write fenced: partition detected ({healthy_peers} healthy peers < {quorum_required} quorum)"
            )));
        }

        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO active_consensus_writes (
                id, tenant_id, region_id, resource_key, payload_hash, raft_term,
                quorum_acks, quorum_required, fenced_rejected, committed_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 0, ?9)",
            params![
                id.to_string(),
                tenant_id.to_string(),
                region_id.to_string(),
                resource_key,
                payload_hash,
                peer.raft_term,
                healthy_peers,
                quorum_required,
                now,
            ],
        )?;
        self.conn
            .query_row(
                "SELECT id, tenant_id, region_id, resource_key, payload_hash, raft_term,
                        quorum_acks, quorum_required, fenced_rejected, committed_at
                 FROM active_consensus_writes WHERE id = ?1",
                params![id.to_string()],
                row_to_write,
            )
            .map_err(StoreError::from)
    }

    pub fn fence_split_brain_region(
        &self,
        tenant_id: Uuid,
        region_id: Uuid,
        reason: &str,
        now: &str,
    ) -> Result<ActiveRegionPeer, StoreError> {
        let reason = reason.trim();
        if reason.is_empty() {
            return Err(StoreError::Parse(
                "fence reason must not be empty".to_string(),
            ));
        }

        let updated = self.conn.execute(
            "UPDATE active_region_peers
             SET fenced = 1, is_leader = 0, fence_reason = ?3, updated_at = ?4
             WHERE tenant_id = ?1 AND id = ?2",
            params![tenant_id.to_string(), region_id.to_string(), reason, now],
        )?;
        if updated == 0 {
            return Err(StoreError::NotFound(region_id));
        }

        self.conn
            .query_row(
                "SELECT id, tenant_id, region_code, endpoint_url, raft_term, is_leader,
                        fenced, fence_reason, last_heartbeat_at, created_at, updated_at
                 FROM active_region_peers WHERE tenant_id = ?1 AND id = ?2",
                params![tenant_id.to_string(), region_id.to_string()],
                row_to_peer,
            )
            .map_err(StoreError::from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quorum_consensus_commits_write_when_majority_peers_healthy() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant = Uuid::new_v4();
        let now = "2026-12-17T18:00:00Z";

        let us_east = store
            .register_active_region_peer(
                NewActiveRegionPeerSpec {
                    tenant_id: tenant,
                    region_code: "us-east-1".to_string(),
                    endpoint_url: "https://cp-us-east.example.net".to_string(),
                    raft_term: 3,
                    is_leader: true,
                },
                now,
            )
            .unwrap();
        store
            .register_active_region_peer(
                NewActiveRegionPeerSpec {
                    tenant_id: tenant,
                    region_code: "eu-central-1".to_string(),
                    endpoint_url: "https://cp-eu-central.example.net".to_string(),
                    raft_term: 3,
                    is_leader: false,
                },
                now,
            )
            .unwrap();
        store
            .register_active_region_peer(
                NewActiveRegionPeerSpec {
                    tenant_id: tenant,
                    region_code: "ap-south-1".to_string(),
                    endpoint_url: "https://cp-ap-south.example.net".to_string(),
                    raft_term: 3,
                    is_leader: false,
                },
                now,
            )
            .unwrap();

        let write = store
            .commit_active_active_write(tenant, us_east.id, "tenant/quota/v1", "sha256:abc123", now)
            .unwrap();
        assert_eq!(write.quorum_acks, 3);
        assert_eq!(write.quorum_required, 2);
        assert!(!write.fenced_rejected);
        assert_eq!(write.raft_term, 3);
    }

    #[test]
    fn fenced_write_rejected_when_partitioned_below_quorum() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant = Uuid::new_v4();
        let now = "2026-12-17T18:05:00Z";

        let p1 = store
            .register_active_region_peer(
                NewActiveRegionPeerSpec {
                    tenant_id: tenant,
                    region_code: "us-east-1".to_string(),
                    endpoint_url: "https://cp-us-east.example.net".to_string(),
                    raft_term: 4,
                    is_leader: true,
                },
                now,
            )
            .unwrap();
        let p2 = store
            .register_active_region_peer(
                NewActiveRegionPeerSpec {
                    tenant_id: tenant,
                    region_code: "eu-central-1".to_string(),
                    endpoint_url: "https://cp-eu-central.example.net".to_string(),
                    raft_term: 4,
                    is_leader: false,
                },
                now,
            )
            .unwrap();
        let p3 = store
            .register_active_region_peer(
                NewActiveRegionPeerSpec {
                    tenant_id: tenant,
                    region_code: "ap-south-1".to_string(),
                    endpoint_url: "https://cp-ap-south.example.net".to_string(),
                    raft_term: 4,
                    is_leader: false,
                },
                now,
            )
            .unwrap();

        // Fence 2 of 3 peers -> only 1 healthy peer remains, below quorum of 2
        store
            .fence_split_brain_region(tenant, p2.id, "wan-partition", now)
            .unwrap();
        store
            .fence_split_brain_region(tenant, p3.id, "wan-partition", now)
            .unwrap();

        let err = store
            .commit_active_active_write(tenant, p1.id, "dns/zone/1", "sha256:def456", now)
            .unwrap_err();
        assert!(err.to_string().contains("partition detected"));
    }

    #[test]
    fn split_brain_fencing_blocks_fenced_region_and_enforces_tenant_isolation() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant_a = Uuid::new_v4();
        let tenant_b = Uuid::new_v4();
        let now = "2026-12-17T18:10:00Z";

        let peer_a1 = store
            .register_active_region_peer(
                NewActiveRegionPeerSpec {
                    tenant_id: tenant_a,
                    region_code: "us-west-2".to_string(),
                    endpoint_url: "https://cp-us-west.example.net".to_string(),
                    raft_term: 5,
                    is_leader: true,
                },
                now,
            )
            .unwrap();
        store
            .register_active_region_peer(
                NewActiveRegionPeerSpec {
                    tenant_id: tenant_a,
                    region_code: "eu-west-1".to_string(),
                    endpoint_url: "https://cp-eu-west.example.net".to_string(),
                    raft_term: 5,
                    is_leader: false,
                },
                now,
            )
            .unwrap();

        // Tenant B cannot fence Tenant A's peer
        assert!(store
            .fence_split_brain_region(tenant_b, peer_a1.id, "cross-tenant", now)
            .is_err());

        let fenced = store
            .fence_split_brain_region(tenant_a, peer_a1.id, "stale-term-leader", now)
            .unwrap();
        assert!(fenced.fenced);
        assert!(!fenced.is_leader);
        assert_eq!(fenced.fence_reason.as_deref(), Some("stale-term-leader"));

        // Writes originating from the fenced region are rejected
        let err = store
            .commit_active_active_write(tenant_a, peer_a1.id, "site/1", "sha256:999", now)
            .unwrap_err();
        assert!(err.to_string().contains("fenced due to split-brain"));
    }
}
