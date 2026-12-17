#![forbid(unsafe_code)]

use crate::{ControlStore, StoreError};
use rusqlite::{params, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum BrokerEngine {
    RedisSentinel,
    ValkeySentinel,
    NatsJetstream,
    RabbitmqQuorum,
}

impl BrokerEngine {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::RedisSentinel => "redis_sentinel",
            Self::ValkeySentinel => "valkey_sentinel",
            Self::NatsJetstream => "nats_jetstream",
            Self::RabbitmqQuorum => "rabbitmq_quorum",
        }
    }

    pub fn parse(value: &str) -> Result<Self, StoreError> {
        match value {
            "redis_sentinel" => Ok(Self::RedisSentinel),
            "valkey_sentinel" => Ok(Self::ValkeySentinel),
            "nats_jetstream" => Ok(Self::NatsJetstream),
            "rabbitmq_quorum" => Ok(Self::RabbitmqQuorum),
            other => Err(StoreError::Parse(format!(
                "unknown broker engine '{other}'"
            ))),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NewManagedBrokerSpec {
    pub tenant_id: Uuid,
    pub name: String,
    pub engine: BrokerEngine,
    pub sentinel_quorum: u32,
    pub tls_enforced: bool,
    pub max_memory_mb: u32,
    pub eviction_alert_pct: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ManagedBroker {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    pub engine: BrokerEngine,
    pub sentinel_quorum: u32,
    pub tls_enforced: bool,
    pub max_memory_mb: u32,
    pub eviction_alert_pct: u32,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct BrokerAclRule {
    pub id: Uuid,
    pub broker_id: Uuid,
    pub tenant_id: Uuid,
    pub username: String,
    pub permissions: String,
    pub revoked: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct BrokerTelemetrySample {
    pub id: Uuid,
    pub broker_id: Uuid,
    pub tenant_id: Uuid,
    pub memory_used_pct: u32,
    pub queue_depth: u64,
    pub evictions_per_sec: u32,
    pub eviction_alert_triggered: bool,
    pub sampled_at: String,
}

fn row_to_broker(row: &Row<'_>) -> Result<ManagedBroker, rusqlite::Error> {
    let id_str: String = row.get(0)?;
    let tenant_str: String = row.get(1)?;
    let engine_str: String = row.get(3)?;
    let tls_int: i64 = row.get(5)?;
    Ok(ManagedBroker {
        id: Uuid::parse_str(&id_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
        })?,
        tenant_id: Uuid::parse_str(&tenant_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(e))
        })?,
        name: row.get(2)?,
        engine: BrokerEngine::parse(&engine_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(3, rusqlite::types::Type::Text, Box::new(e))
        })?,
        sentinel_quorum: row.get(4)?,
        tls_enforced: tls_int != 0,
        max_memory_mb: row.get(6)?,
        eviction_alert_pct: row.get(7)?,
        created_at: row.get(8)?,
        updated_at: row.get(9)?,
    })
}

fn row_to_acl(row: &Row<'_>) -> Result<BrokerAclRule, rusqlite::Error> {
    let id_str: String = row.get(0)?;
    let broker_str: String = row.get(1)?;
    let tenant_str: String = row.get(2)?;
    let revoked_int: i64 = row.get(5)?;
    Ok(BrokerAclRule {
        id: Uuid::parse_str(&id_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
        })?,
        broker_id: Uuid::parse_str(&broker_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(e))
        })?,
        tenant_id: Uuid::parse_str(&tenant_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(2, rusqlite::types::Type::Text, Box::new(e))
        })?,
        username: row.get(3)?,
        permissions: row.get(4)?,
        revoked: revoked_int != 0,
        created_at: row.get(6)?,
    })
}

fn row_to_sample(row: &Row<'_>) -> Result<BrokerTelemetrySample, rusqlite::Error> {
    let id_str: String = row.get(0)?;
    let broker_str: String = row.get(1)?;
    let tenant_str: String = row.get(2)?;
    let queue_depth: i64 = row.get(4)?;
    let alert_int: i64 = row.get(6)?;
    Ok(BrokerTelemetrySample {
        id: Uuid::parse_str(&id_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
        })?,
        broker_id: Uuid::parse_str(&broker_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(e))
        })?,
        tenant_id: Uuid::parse_str(&tenant_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(2, rusqlite::types::Type::Text, Box::new(e))
        })?,
        memory_used_pct: row.get(3)?,
        queue_depth: u64::try_from(queue_depth).unwrap_or(0),
        evictions_per_sec: row.get(5)?,
        eviction_alert_triggered: alert_int != 0,
        sampled_at: row.get(7)?,
    })
}

impl ControlStore {
    pub fn create_managed_broker(
        &self,
        spec: NewManagedBrokerSpec,
        now: &str,
    ) -> Result<ManagedBroker, StoreError> {
        let name = spec.name.trim().to_ascii_lowercase();
        if name.is_empty()
            || spec.sentinel_quorum == 0
            || spec.max_memory_mb == 0
            || !(1..=100).contains(&spec.eviction_alert_pct)
        {
            return Err(StoreError::Parse(
                "invalid managed broker specification".to_string(),
            ));
        }
        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO managed_brokers (
                id, tenant_id, name, engine, sentinel_quorum, tls_enforced, max_memory_mb, eviction_alert_pct, created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9)",
            params![
                id.to_string(),
                spec.tenant_id.to_string(),
                name,
                spec.engine.as_str(),
                spec.sentinel_quorum,
                if spec.tls_enforced { 1 } else { 0 },
                spec.max_memory_mb,
                spec.eviction_alert_pct,
                now,
            ],
        )?;
        self.conn
            .query_row(
                "SELECT id, tenant_id, name, engine, sentinel_quorum, tls_enforced, max_memory_mb, eviction_alert_pct, created_at, updated_at
                 FROM managed_brokers WHERE id = ?1",
                params![id.to_string()],
                row_to_broker,
            )
            .map_err(StoreError::from)
    }

    pub fn list_managed_brokers(&self, tenant_id: Uuid) -> Result<Vec<ManagedBroker>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, tenant_id, name, engine, sentinel_quorum, tls_enforced, max_memory_mb, eviction_alert_pct, created_at, updated_at
             FROM managed_brokers WHERE tenant_id = ?1 ORDER BY name ASC",
        )?;
        let rows = stmt.query_map(params![tenant_id.to_string()], row_to_broker)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }

    pub fn create_broker_acl(
        &self,
        tenant_id: Uuid,
        broker_id: Uuid,
        username: &str,
        permissions: &str,
        now: &str,
    ) -> Result<(BrokerAclRule, String), StoreError> {
        let exists: Option<String> = self
            .conn
            .query_row(
                "SELECT id FROM managed_brokers WHERE tenant_id = ?1 AND id = ?2",
                params![tenant_id.to_string(), broker_id.to_string()],
                |row| row.get(0),
            )
            .optional()?;
        if exists.is_none() {
            return Err(StoreError::NotFound(broker_id));
        }
        if username.trim().is_empty() || permissions.trim().is_empty() {
            return Err(StoreError::Parse(
                "username and permissions must be non-empty".to_string(),
            ));
        }
        let id = Uuid::new_v4();
        let plaintext_token = format!("fpb_{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
        let token_hash = crate::sha256_hex(plaintext_token.as_bytes());
        self.conn.execute(
            "INSERT INTO broker_acl_rules (
                id, broker_id, tenant_id, username, permissions, token_hash, revoked, created_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0, ?7)",
            params![
                id.to_string(),
                broker_id.to_string(),
                tenant_id.to_string(),
                username.trim(),
                permissions.trim(),
                token_hash,
                now,
            ],
        )?;
        let acl = self.conn.query_row(
            "SELECT id, broker_id, tenant_id, username, permissions, revoked, created_at
             FROM broker_acl_rules WHERE id = ?1",
            params![id.to_string()],
            row_to_acl,
        )?;
        Ok((acl, plaintext_token))
    }

    pub fn record_broker_telemetry(
        &self,
        tenant_id: Uuid,
        broker_id: Uuid,
        memory_used_pct: u32,
        queue_depth: u64,
        evictions_per_sec: u32,
        now: &str,
    ) -> Result<BrokerTelemetrySample, StoreError> {
        let alert_pct: Option<u32> = self
            .conn
            .query_row(
                "SELECT eviction_alert_pct FROM managed_brokers WHERE tenant_id = ?1 AND id = ?2",
                params![tenant_id.to_string(), broker_id.to_string()],
                |row| row.get(0),
            )
            .optional()?;
        let Some(threshold) = alert_pct else {
            return Err(StoreError::NotFound(broker_id));
        };
        let alert_triggered = memory_used_pct >= threshold || evictions_per_sec > 0;
        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO broker_telemetry_samples (
                id, broker_id, tenant_id, memory_used_pct, queue_depth, evictions_per_sec, eviction_alert_triggered, sampled_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                id.to_string(),
                broker_id.to_string(),
                tenant_id.to_string(),
                memory_used_pct,
                i64::try_from(queue_depth).unwrap_or(i64::MAX),
                evictions_per_sec,
                if alert_triggered { 1 } else { 0 },
                now,
            ],
        )?;
        self.conn
            .query_row(
                "SELECT id, broker_id, tenant_id, memory_used_pct, queue_depth, evictions_per_sec, eviction_alert_triggered, sampled_at
                 FROM broker_telemetry_samples WHERE id = ?1",
                params![id.to_string()],
                row_to_sample,
            )
            .map_err(StoreError::from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn managed_broker_acl_and_eviction_alerts_work() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant_a = Uuid::new_v4();
        let tenant_b = Uuid::new_v4();

        let broker = store
            .create_managed_broker(
                NewManagedBrokerSpec {
                    tenant_id: tenant_a,
                    name: "valkey-cache-eu".to_string(),
                    engine: BrokerEngine::ValkeySentinel,
                    sentinel_quorum: 3,
                    tls_enforced: true,
                    max_memory_mb: 4096,
                    eviction_alert_pct: 85,
                },
                "2026-12-17T16:00:00Z",
            )
            .unwrap();
        assert!(broker.tls_enforced);

        let (acl, token) = store
            .create_broker_acl(
                tenant_a,
                broker.id,
                "app-worker",
                "+@read +@write ~app:*",
                "2026-12-17T16:01:00Z",
            )
            .unwrap();
        assert!(token.starts_with("fpb_"));
        assert!(!acl.revoked);

        // Tenant B cannot create ACL on Tenant A's broker
        assert!(store
            .create_broker_acl(tenant_b, broker.id, "bad", "+@all", "2026-12-17T16:01:00Z")
            .is_err());

        let normal = store
            .record_broker_telemetry(tenant_a, broker.id, 60, 120, 0, "2026-12-17T16:02:00Z")
            .unwrap();
        assert!(!normal.eviction_alert_triggered);

        let alert = store
            .record_broker_telemetry(tenant_a, broker.id, 90, 500, 12, "2026-12-17T16:03:00Z")
            .unwrap();
        assert!(alert.eviction_alert_triggered);
    }
}
