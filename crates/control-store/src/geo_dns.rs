#![forbid(unsafe_code)]

use crate::{ControlStore, StoreError};
use rusqlite::{params, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum GeoDnsFailoverMode {
    WeightedHealthy,
    LowestLatency,
    PrimaryWithFallback,
}

impl GeoDnsFailoverMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::WeightedHealthy => "weighted_healthy",
            Self::LowestLatency => "lowest_latency",
            Self::PrimaryWithFallback => "primary_with_fallback",
        }
    }

    pub fn parse(value: &str) -> Result<Self, StoreError> {
        match value {
            "weighted_healthy" => Ok(Self::WeightedHealthy),
            "lowest_latency" => Ok(Self::LowestLatency),
            "primary_with_fallback" => Ok(Self::PrimaryWithFallback),
            other => Err(StoreError::Parse(format!(
                "unknown geo dns failover mode '{other}'"
            ))),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct GeoDnsTarget {
    pub pop_id: String,
    pub region: String,
    #[serde(default)]
    pub countries: Vec<String>,
    pub endpoint_ip: String,
    pub weight: u32,
    #[serde(default)]
    pub fallback: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NewGeoDnsPolicySpec {
    pub tenant_id: Uuid,
    pub zone_id: Uuid,
    pub fqdn: String,
    pub mode: GeoDnsFailoverMode,
    pub targets: Vec<GeoDnsTarget>,
    pub failover_threshold_ms: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GeoDnsPolicy {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub zone_id: Uuid,
    pub fqdn: String,
    pub mode: GeoDnsFailoverMode,
    pub targets: Vec<GeoDnsTarget>,
    pub failover_threshold_ms: u32,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PopHealthProbe {
    pub tenant_id: Uuid,
    pub pop_id: String,
    pub region: String,
    pub healthy: bool,
    pub latency_ms: u32,
    pub checked_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GeoResolveCandidate {
    pub pop_id: String,
    pub region: String,
    pub endpoint_ip: String,
    pub weight: u32,
    pub healthy: bool,
    pub latency_ms: Option<u32>,
    pub geo_matched: bool,
    pub fallback: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GeoResolveDecision {
    pub fqdn: String,
    pub mode: GeoDnsFailoverMode,
    pub selected_pop_id: String,
    pub selected_region: String,
    pub selected_endpoint_ip: String,
    pub reason: String,
    pub failover_active: bool,
    pub candidates: Vec<GeoResolveCandidate>,
}

fn validate_targets(targets: &[GeoDnsTarget]) -> Result<(), StoreError> {
    if targets.is_empty() {
        return Err(StoreError::Parse(
            "geo dns policy must define at least one target".to_string(),
        ));
    }
    for target in targets {
        if target.pop_id.trim().is_empty()
            || target.region.trim().is_empty()
            || target.endpoint_ip.trim().is_empty()
        {
            return Err(StoreError::Parse(
                "geo dns target pop_id, region, and endpoint_ip must be non-empty".to_string(),
            ));
        }
        if target.weight == 0 {
            return Err(StoreError::Parse(format!(
                "geo dns target '{}' weight must be >= 1",
                target.pop_id
            )));
        }
    }
    Ok(())
}

fn row_to_policy(row: &Row<'_>) -> Result<GeoDnsPolicy, rusqlite::Error> {
    let id_str: String = row.get(0)?;
    let tenant_str: String = row.get(1)?;
    let zone_str: String = row.get(2)?;
    let fqdn: String = row.get(3)?;
    let mode_str: String = row.get(4)?;
    let targets_json: String = row.get(5)?;
    let failover_threshold_ms: u32 = row.get(6)?;
    let created_at: String = row.get(7)?;
    let updated_at: String = row.get(8)?;

    let id = Uuid::parse_str(&id_str).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
    })?;
    let tenant_id = Uuid::parse_str(&tenant_str).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(e))
    })?;
    let zone_id = Uuid::parse_str(&zone_str).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(2, rusqlite::types::Type::Text, Box::new(e))
    })?;
    let mode = GeoDnsFailoverMode::parse(&mode_str).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(4, rusqlite::types::Type::Text, Box::new(e))
    })?;
    let targets: Vec<GeoDnsTarget> = serde_json::from_str(&targets_json).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(5, rusqlite::types::Type::Text, Box::new(e))
    })?;

    Ok(GeoDnsPolicy {
        id,
        tenant_id,
        zone_id,
        fqdn,
        mode,
        targets,
        failover_threshold_ms,
        created_at,
        updated_at,
    })
}

fn row_to_probe(row: &Row<'_>) -> Result<PopHealthProbe, rusqlite::Error> {
    let tenant_str: String = row.get(0)?;
    let tenant_id = Uuid::parse_str(&tenant_str).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
    })?;
    let healthy_int: i64 = row.get(3)?;
    Ok(PopHealthProbe {
        tenant_id,
        pop_id: row.get(1)?,
        region: row.get(2)?,
        healthy: healthy_int != 0,
        latency_ms: row.get(4)?,
        checked_at: row.get(5)?,
    })
}

impl ControlStore {
    pub fn upsert_geo_dns_policy(
        &self,
        spec: NewGeoDnsPolicySpec,
        now: &str,
    ) -> Result<GeoDnsPolicy, StoreError> {
        let NewGeoDnsPolicySpec {
            tenant_id,
            zone_id,
            fqdn,
            mode,
            targets,
            failover_threshold_ms,
        } = spec;
        let normalized_fqdn = fqdn.trim().trim_end_matches('.').to_ascii_lowercase();
        if normalized_fqdn.is_empty() {
            return Err(StoreError::Parse(
                "geo dns fqdn must not be empty".to_string(),
            ));
        }
        if failover_threshold_ms == 0 {
            return Err(StoreError::Parse(
                "failover_threshold_ms must be >= 1".to_string(),
            ));
        }
        validate_targets(&targets)?;
        let targets_json = serde_json::to_string(&targets)?;

        let existing_id: Option<String> = self
            .conn
            .query_row(
                "SELECT id FROM geo_dns_policies WHERE tenant_id = ?1 AND fqdn = ?2",
                params![tenant_id.to_string(), normalized_fqdn],
                |row| row.get(0),
            )
            .optional()?;

        let id = match existing_id {
            Some(id_str) => Uuid::parse_str(&id_str)
                .map_err(|e| StoreError::Parse(format!("invalid policy id: {e}")))?,
            None => Uuid::new_v4(),
        };

        self.conn.execute(
            "INSERT INTO geo_dns_policies (
                id, tenant_id, zone_id, fqdn, mode, targets_json, failover_threshold_ms, created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8)
             ON CONFLICT(id) DO UPDATE SET
                zone_id = excluded.zone_id,
                mode = excluded.mode,
                targets_json = excluded.targets_json,
                failover_threshold_ms = excluded.failover_threshold_ms,
                updated_at = excluded.updated_at",
            params![
                id.to_string(),
                tenant_id.to_string(),
                zone_id.to_string(),
                normalized_fqdn,
                mode.as_str(),
                targets_json,
                failover_threshold_ms,
                now,
            ],
        )?;

        self.conn
            .query_row(
                "SELECT id, tenant_id, zone_id, fqdn, mode, targets_json, failover_threshold_ms, created_at, updated_at
                 FROM geo_dns_policies WHERE id = ?1",
                params![id.to_string()],
                row_to_policy,
            )
            .map_err(StoreError::from)
    }

    pub fn list_geo_dns_policies(&self, tenant_id: Uuid) -> Result<Vec<GeoDnsPolicy>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, tenant_id, zone_id, fqdn, mode, targets_json, failover_threshold_ms, created_at, updated_at
             FROM geo_dns_policies WHERE tenant_id = ?1 ORDER BY fqdn ASC",
        )?;
        let rows = stmt.query_map(params![tenant_id.to_string()], row_to_policy)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }

    pub fn record_pop_health_probe(
        &self,
        tenant_id: Uuid,
        pop_id: &str,
        region: &str,
        healthy: bool,
        latency_ms: u32,
        checked_at: &str,
    ) -> Result<PopHealthProbe, StoreError> {
        let pop = pop_id.trim();
        let reg = region.trim();
        if pop.is_empty() || reg.is_empty() {
            return Err(StoreError::Parse(
                "pop_id and region must be non-empty".to_string(),
            ));
        }

        self.conn.execute(
            "INSERT INTO pop_health_probes (tenant_id, pop_id, region, healthy, latency_ms, checked_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(tenant_id, pop_id) DO UPDATE SET
                region = excluded.region,
                healthy = excluded.healthy,
                latency_ms = excluded.latency_ms,
                checked_at = excluded.checked_at",
            params![
                tenant_id.to_string(),
                pop,
                reg,
                if healthy { 1 } else { 0 },
                latency_ms,
                checked_at,
            ],
        )?;

        self.conn
            .query_row(
                "SELECT tenant_id, pop_id, region, healthy, latency_ms, checked_at
                 FROM pop_health_probes WHERE tenant_id = ?1 AND pop_id = ?2",
                params![tenant_id.to_string(), pop],
                row_to_probe,
            )
            .map_err(StoreError::from)
    }

    pub fn list_pop_health_probes(
        &self,
        tenant_id: Uuid,
    ) -> Result<Vec<PopHealthProbe>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT tenant_id, pop_id, region, healthy, latency_ms, checked_at
             FROM pop_health_probes WHERE tenant_id = ?1 ORDER BY pop_id ASC",
        )?;
        let rows = stmt.query_map(params![tenant_id.to_string()], row_to_probe)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }

    pub fn resolve_geo_dns(
        &self,
        tenant_id: Uuid,
        fqdn: &str,
        client_region: Option<&str>,
        client_country: Option<&str>,
    ) -> Result<Option<GeoResolveDecision>, StoreError> {
        let normalized_fqdn = fqdn.trim().trim_end_matches('.').to_ascii_lowercase();
        let Some(policy) = self
            .conn
            .query_row(
                "SELECT id, tenant_id, zone_id, fqdn, mode, targets_json, failover_threshold_ms, created_at, updated_at
                 FROM geo_dns_policies WHERE tenant_id = ?1 AND fqdn = ?2",
                params![tenant_id.to_string(), normalized_fqdn],
                row_to_policy,
            )
            .optional()?
        else {
            return Ok(None);
        };

        let probes = self.list_pop_health_probes(tenant_id)?;
        let client_reg = client_region.map(|r| r.trim().to_ascii_lowercase());
        let client_cc = client_country.map(|c| c.trim().to_ascii_uppercase());

        let mut candidates: Vec<GeoResolveCandidate> = policy
            .targets
            .iter()
            .map(|target| {
                let probe = probes.iter().find(|p| p.pop_id == target.pop_id);
                let (healthy, latency_ms) = match probe {
                    Some(p) => (
                        p.healthy && p.latency_ms <= policy.failover_threshold_ms,
                        Some(p.latency_ms),
                    ),
                    None => (true, None),
                };
                let region_match = client_reg
                    .as_deref()
                    .is_some_and(|reg| target.region.eq_ignore_ascii_case(reg));
                let country_match = client_cc
                    .as_deref()
                    .is_some_and(|cc| target.countries.iter().any(|c| c.eq_ignore_ascii_case(cc)));

                GeoResolveCandidate {
                    pop_id: target.pop_id.clone(),
                    region: target.region.clone(),
                    endpoint_ip: target.endpoint_ip.clone(),
                    weight: target.weight,
                    healthy,
                    latency_ms,
                    geo_matched: region_match || country_match,
                    fallback: target.fallback,
                }
            })
            .collect();

        // Selection priority:
        // 1. Healthy geo-matched non-fallback targets
        // 2. Healthy non-fallback targets (failover from geo-matched if geo target unhealthy)
        // 3. Healthy fallback targets (explicit failover)
        // 4. Any target (degraded mode when all POPs unhealthy)
        let geo_requested = client_reg.is_some() || client_cc.is_some();
        let any_geo_matched_healthy = candidates
            .iter()
            .any(|c| c.healthy && c.geo_matched && !c.fallback);
        let any_primary_healthy = candidates.iter().any(|c| c.healthy && !c.fallback);
        let any_fallback_healthy = candidates.iter().any(|c| c.healthy && c.fallback);

        let (pool, reason, failover_active): (Vec<&GeoResolveCandidate>, &str, bool) =
            if any_geo_matched_healthy {
                (
                    candidates
                        .iter()
                        .filter(|c| c.healthy && c.geo_matched && !c.fallback)
                        .collect(),
                    "geo_match",
                    false,
                )
            } else if any_primary_healthy {
                (
                    candidates
                        .iter()
                        .filter(|c| c.healthy && !c.fallback)
                        .collect(),
                    if geo_requested {
                        "geo_failover_primary"
                    } else {
                        "weighted_healthy"
                    },
                    geo_requested && candidates.iter().any(|c| c.geo_matched),
                )
            } else if any_fallback_healthy {
                (
                    candidates
                        .iter()
                        .filter(|c| c.healthy && c.fallback)
                        .collect(),
                    "failover_fallback",
                    true,
                )
            } else {
                (candidates.iter().collect(), "degraded_all_unhealthy", true)
            };

        let selected = match policy.mode {
            GeoDnsFailoverMode::LowestLatency => pool.into_iter().min_by_key(|c| {
                (
                    c.latency_ms.unwrap_or(u32::MAX),
                    std::cmp::Reverse(c.weight),
                )
            }),
            GeoDnsFailoverMode::WeightedHealthy | GeoDnsFailoverMode::PrimaryWithFallback => pool
                .into_iter()
                .max_by_key(|c| (c.weight, std::cmp::Reverse(c.latency_ms.unwrap_or(0)))),
        }
        .ok_or_else(|| StoreError::Parse("no candidate targets available".to_string()))?
        .clone();

        candidates.sort_by(|a, b| a.pop_id.cmp(&b.pop_id));

        Ok(Some(GeoResolveDecision {
            fqdn: policy.fqdn,
            mode: policy.mode,
            selected_pop_id: selected.pop_id,
            selected_region: selected.region,
            selected_endpoint_ip: selected.endpoint_ip,
            reason: reason.to_string(),
            failover_active,
            candidates,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn geo_dns_routes_by_region_and_fails_over_when_pop_unhealthy() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant_a = Uuid::new_v4();
        let tenant_b = Uuid::new_v4();
        let zone_id = Uuid::new_v4();

        store
            .upsert_geo_dns_policy(
                NewGeoDnsPolicySpec {
                    tenant_id: tenant_a,
                    zone_id,
                    fqdn: "edge.example.com.".to_string(),
                    mode: GeoDnsFailoverMode::WeightedHealthy,
                    targets: vec![
                        GeoDnsTarget {
                            pop_id: "fra-1".to_string(),
                            region: "eu-central".to_string(),
                            countries: vec!["DE".to_string(), "FR".to_string()],
                            endpoint_ip: "198.51.100.10".to_string(),
                            weight: 100,
                            fallback: false,
                        },
                        GeoDnsTarget {
                            pop_id: "iad-1".to_string(),
                            region: "us-east".to_string(),
                            countries: vec!["US".to_string()],
                            endpoint_ip: "198.51.100.20".to_string(),
                            weight: 80,
                            fallback: false,
                        },
                        GeoDnsTarget {
                            pop_id: "lhr-fb".to_string(),
                            region: "eu-west".to_string(),
                            countries: vec!["GB".to_string()],
                            endpoint_ip: "198.51.100.99".to_string(),
                            weight: 50,
                            fallback: true,
                        },
                    ],
                    failover_threshold_ms: 250,
                },
                "2026-12-17T16:00:00Z",
            )
            .unwrap();

        // Healthy probes: EU client gets fra-1
        store
            .record_pop_health_probe(
                tenant_a,
                "fra-1",
                "eu-central",
                true,
                18,
                "2026-12-17T16:01:00Z",
            )
            .unwrap();
        store
            .record_pop_health_probe(
                tenant_a,
                "iad-1",
                "us-east",
                true,
                95,
                "2026-12-17T16:01:00Z",
            )
            .unwrap();

        let eu_decision = store
            .resolve_geo_dns(tenant_a, "edge.example.com", Some("eu-central"), Some("DE"))
            .unwrap()
            .unwrap();
        assert_eq!(eu_decision.selected_pop_id, "fra-1");
        assert_eq!(eu_decision.reason, "geo_match");
        assert!(!eu_decision.failover_active);

        // Tenant B cannot see Tenant A's policy
        assert!(store
            .resolve_geo_dns(tenant_b, "edge.example.com", Some("eu-central"), None)
            .unwrap()
            .is_none());

        // fra-1 exceeds latency threshold -> failover to healthy primary iad-1
        store
            .record_pop_health_probe(
                tenant_a,
                "fra-1",
                "eu-central",
                true,
                400,
                "2026-12-17T16:02:00Z",
            )
            .unwrap();
        let failover_1 = store
            .resolve_geo_dns(tenant_a, "edge.example.com", Some("eu-central"), Some("DE"))
            .unwrap()
            .unwrap();
        assert_eq!(failover_1.selected_pop_id, "iad-1");
        assert_eq!(failover_1.reason, "geo_failover_primary");
        assert!(failover_1.failover_active);

        // iad-1 goes down too -> failover to explicit fallback lhr-fb
        store
            .record_pop_health_probe(
                tenant_a,
                "iad-1",
                "us-east",
                false,
                0,
                "2026-12-17T16:03:00Z",
            )
            .unwrap();
        let failover_2 = store
            .resolve_geo_dns(tenant_a, "edge.example.com", Some("eu-central"), Some("DE"))
            .unwrap()
            .unwrap();
        assert_eq!(failover_2.selected_pop_id, "lhr-fb");
        assert_eq!(failover_2.reason, "failover_fallback");
        assert!(failover_2.failover_active);
    }
}
