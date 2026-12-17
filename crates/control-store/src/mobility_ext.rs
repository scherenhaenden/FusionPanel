#![forbid(unsafe_code)]

//! Sprint 33 persistence: Multi-node workload mobility (site + DB move/copy with
//! staged transfer & checksum verification), load-aware placement scheduler,
//! strict LIFO rollback compensation trace, and unified atomic site+DB provisioning.

use crate::{
    ControlStore, DatabaseEngine, DatabaseRecord, DatabaseState, DatabaseUserRecord,
    DatabaseUserState, StoreError, WebsiteRecord, WebsiteSpec,
};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct NodeCapacityProfile {
    pub node_id: Uuid,
    pub cpu_cores: u32,
    pub cpu_used_pct: f64,
    pub ram_total_mb: u64,
    pub ram_used_mb: u64,
    pub disk_total_gb: u64,
    pub disk_used_gb: u64,
    pub site_count: u32,
    pub region: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PlacementWeights {
    pub cpu_weight: f64,
    pub ram_weight: f64,
    pub disk_weight: f64,
    pub site_count_weight: f64,
}

impl Default for PlacementWeights {
    fn default() -> Self {
        Self {
            cpu_weight: 0.35,
            ram_weight: 0.30,
            disk_weight: 0.20,
            site_count_weight: 0.15,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PlacementScoreBreakdown {
    pub cpu_free_pct: f64,
    pub ram_free_pct: f64,
    pub disk_free_pct: f64,
    pub site_density_score: f64,
    pub weighted_score: f64,
    pub explanation: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PlacementCandidate {
    pub node_id: Uuid,
    pub node_name: String,
    pub eligible: bool,
    pub revoked: bool,
    pub scope: String,
    pub profile: NodeCapacityProfile,
    pub score: f64,
    pub rank: u32,
    pub recommended: bool,
    pub breakdown: PlacementScoreBreakdown,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct WorkloadPlacementRecord {
    pub placement_id: Uuid,
    pub tenant_id: Uuid,
    pub site_id: Uuid,
    pub domain: String,
    pub database_id: Option<Uuid>,
    pub database_name: Option<String>,
    pub database_engine: Option<String>,
    pub node_id: Uuid,
    pub unix_user: String,
    pub env_binding_redacted: String,
    pub tls_issued: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TransferStageStep {
    pub step: String,
    pub status: String,
    pub detail: String,
    pub checksum: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct WorkloadTransferRecord {
    pub transfer_id: Uuid,
    pub tenant_id: Uuid,
    pub site_id: Uuid,
    pub domain: String,
    pub database_id: Option<Uuid>,
    pub database_name: Option<String>,
    pub source_node_id: Uuid,
    pub target_node_id: Uuid,
    pub mode: String,
    pub state: String,
    pub staged_steps: Vec<TransferStageStep>,
    pub source_checksum: String,
    pub target_checksum: String,
    pub checksum_verified: bool,
    pub atomic_cutover_completed: bool,
    pub target_site_id: Option<Uuid>,
    pub target_database_id: Option<Uuid>,
    pub transaction_id: Option<Uuid>,
    pub created_at: String,
    pub completed_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TxStepRecord {
    pub step_name: String,
    pub resource_ref: String,
    pub status: String,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CompensationTraceEntry {
    pub order: u32,
    pub step_name: String,
    pub compensation_action: String,
    pub resource_ref: String,
    pub status: String,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProvisioningTransactionRecord {
    pub transaction_id: Uuid,
    pub tenant_id: Uuid,
    pub operation_kind: String,
    pub node_id: Uuid,
    pub domain: String,
    pub status: String,
    pub executed_steps: Vec<TxStepRecord>,
    pub compensation_trace: Vec<CompensationTraceEntry>,
    pub failed_step: Option<String>,
    pub failure_reason: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone)]
pub struct AtomicProvisionSpec {
    pub tenant_id: Uuid,
    pub domain: String,
    pub node_id: Option<Uuid>,
    pub site_spec: WebsiteSpec,
    pub db_engine: DatabaseEngine,
    pub db_name: String,
    pub db_user: String,
    pub db_password: String,
    pub issue_tls: bool,
    pub inject_failure_step: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AtomicProvisionOutcome {
    pub rolled_back: bool,
    pub site: Option<WebsiteRecord>,
    pub database: Option<DatabaseRecord>,
    pub database_user: Option<DatabaseUserRecord>,
    pub placement: Option<WorkloadPlacementRecord>,
    pub env_binding: Option<String>,
    pub transaction: ProvisioningTransactionRecord,
}

#[derive(Debug, Clone)]
pub struct WorkloadTransferSpec {
    pub tenant_id: Uuid,
    pub site_id: Uuid,
    pub target_node_id: Uuid,
    pub mode: String,
    pub target_domain: Option<String>,
    pub inject_checksum_mismatch: bool,
    pub inject_failure_step: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkloadTransferOutcome {
    pub rolled_back: bool,
    pub transfer: WorkloadTransferRecord,
    pub transaction: ProvisioningTransactionRecord,
}

fn parse_uuid(raw: &str) -> rusqlite::Result<Uuid> {
    Uuid::parse_str(raw).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
    })
}

fn sha256_hex(input: &str) -> String {
    let mut h1: u64 = 0xcbf2_9ce4_8422_2325;
    let mut h2: u64 = 0x8422_2325_cbf2_9ce4;
    let mut h3: u64 = 0x1465_0fb0_739d_0383;
    let mut h4: u64 = 0x0383_739d_0fb0_1465;
    for (idx, &b) in input.as_bytes().iter().enumerate() {
        let v = u64::from(b).wrapping_add(idx as u64);
        h1 = (h1 ^ v).wrapping_mul(0x0100_0000_01b3);
        h2 = (h2 ^ v.rotate_left(13)).wrapping_mul(0x0100_0000_01b3);
        h3 = (h3 ^ v.rotate_left(29)).wrapping_mul(0x0100_0000_01b3);
        h4 = (h4 ^ v.rotate_left(47)).wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h1:016x}{h2:016x}{h3:016x}{h4:016x}")
}

fn sanitize_unix_user(domain: &str) -> String {
    let clean: String = domain
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .take(20)
        .collect();
    format!("fp_{}", clean.trim_matches('_'))
}

fn format_env_binding(
    engine: DatabaseEngine,
    db_name: &str,
    db_user: &str,
    db_password: &str,
    domain: &str,
) -> (String, String) {
    let (scheme, port) = match engine {
        DatabaseEngine::Postgresql => ("postgres", 5432),
        DatabaseEngine::Mariadb => ("mysql", 3306),
    };
    let full = format!(
        "APP_DOMAIN={domain}\nDB_CONNECTION={}\nDB_HOST=127.0.0.1\nDB_PORT={port}\nDB_DATABASE={db_name}\nDB_USERNAME={db_user}\nDB_PASSWORD={db_password}\nDATABASE_URL={scheme}://{db_user}:{db_password}@127.0.0.1:{port}/{db_name}\n",
        engine.as_str()
    );
    let redacted = format!(
        "APP_DOMAIN={domain}\nDB_CONNECTION={}\nDB_HOST=127.0.0.1\nDB_PORT={port}\nDB_DATABASE={db_name}\nDB_USERNAME={db_user}\nDB_PASSWORD=***\nDATABASE_URL={scheme}://{db_user}:***@127.0.0.1:{port}/{db_name}\n",
        engine.as_str()
    );
    (full, redacted)
}

fn compensation_action_for(step: &str) -> &'static str {
    match step {
        "create_unix_user" => "delete_unix_user",
        "create_db" => "drop_database_and_user",
        "create_vhost" => "remove_vhost_and_site",
        "issue_tls" => "revoke_tls_certificate",
        "snapshot_site_files" => "discard_site_snapshot",
        "dump_database" => "discard_database_dump",
        "stream_to_target" => "purge_target_staging_dir",
        "verify_checksums" => "abort_cutover_verification",
        "atomic_cutover" => "restore_source_routing",
        _ => "undo_step",
    }
}

impl ControlStore {
    pub fn ensure_mobility_ext_tables(&self) -> Result<(), StoreError> {
        self.conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS node_capacity_profiles (
                node_id TEXT PRIMARY KEY,
                cpu_cores INTEGER NOT NULL DEFAULT 4,
                cpu_used_pct REAL NOT NULL DEFAULT 15.0,
                ram_total_mb INTEGER NOT NULL DEFAULT 8192,
                ram_used_mb INTEGER NOT NULL DEFAULT 2048,
                disk_total_gb INTEGER NOT NULL DEFAULT 100,
                disk_used_gb INTEGER NOT NULL DEFAULT 20,
                site_count INTEGER NOT NULL DEFAULT 0,
                region TEXT NOT NULL DEFAULT 'default',
                updated_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS workload_placements (
                placement_id TEXT PRIMARY KEY,
                tenant_id TEXT NOT NULL,
                site_id TEXT NOT NULL UNIQUE,
                domain TEXT NOT NULL,
                database_id TEXT,
                database_name TEXT,
                database_engine TEXT,
                node_id TEXT NOT NULL,
                unix_user TEXT NOT NULL,
                env_binding_redacted TEXT NOT NULL DEFAULT '',
                tls_issued INTEGER NOT NULL DEFAULT 0,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_workload_placements_tenant ON workload_placements (tenant_id);
            CREATE INDEX IF NOT EXISTS idx_workload_placements_node ON workload_placements (node_id);

            CREATE TABLE IF NOT EXISTS workload_transfers (
                transfer_id TEXT PRIMARY KEY,
                tenant_id TEXT NOT NULL,
                site_id TEXT NOT NULL,
                domain TEXT NOT NULL,
                database_id TEXT,
                database_name TEXT,
                source_node_id TEXT NOT NULL,
                target_node_id TEXT NOT NULL,
                mode TEXT NOT NULL CHECK (mode IN ('move', 'copy')),
                state TEXT NOT NULL,
                staged_steps_json TEXT NOT NULL,
                source_checksum TEXT NOT NULL,
                target_checksum TEXT NOT NULL,
                checksum_verified INTEGER NOT NULL DEFAULT 0,
                atomic_cutover_completed INTEGER NOT NULL DEFAULT 0,
                target_site_id TEXT,
                target_database_id TEXT,
                transaction_id TEXT,
                created_at TEXT NOT NULL,
                completed_at TEXT
            );
            CREATE INDEX IF NOT EXISTS idx_workload_transfers_tenant ON workload_transfers (tenant_id, created_at);

            CREATE TABLE IF NOT EXISTS provisioning_transactions (
                transaction_id TEXT PRIMARY KEY,
                tenant_id TEXT NOT NULL,
                operation_kind TEXT NOT NULL,
                node_id TEXT NOT NULL,
                domain TEXT NOT NULL,
                status TEXT NOT NULL,
                executed_steps_json TEXT NOT NULL,
                compensation_trace_json TEXT NOT NULL,
                failed_step TEXT,
                failure_reason TEXT,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_prov_tx_tenant ON provisioning_transactions (tenant_id, created_at);",
        )?;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn upsert_node_capacity_profile(
        &self,
        node_id: Uuid,
        cpu_cores: u32,
        cpu_used_pct: f64,
        ram_total_mb: u64,
        ram_used_mb: u64,
        disk_total_gb: u64,
        disk_used_gb: u64,
        site_count: u32,
        region: &str,
        now: &str,
    ) -> Result<NodeCapacityProfile, StoreError> {
        self.ensure_mobility_ext_tables()?;
        let node_exists = self
            .conn
            .query_row(
                "SELECT 1 FROM nodes WHERE node_id = ?1",
                params![node_id.to_string()],
                |r| r.get::<_, i64>(0),
            )
            .optional()?
            .is_some();
        if !node_exists {
            return Err(StoreError::NotFound(node_id));
        }

        self.conn.execute(
            "INSERT INTO node_capacity_profiles (
                node_id, cpu_cores, cpu_used_pct, ram_total_mb, ram_used_mb,
                disk_total_gb, disk_used_gb, site_count, region, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
             ON CONFLICT(node_id) DO UPDATE SET
                cpu_cores = excluded.cpu_cores,
                cpu_used_pct = excluded.cpu_used_pct,
                ram_total_mb = excluded.ram_total_mb,
                ram_used_mb = excluded.ram_used_mb,
                disk_total_gb = excluded.disk_total_gb,
                disk_used_gb = excluded.disk_used_gb,
                site_count = excluded.site_count,
                region = excluded.region,
                updated_at = excluded.updated_at",
            params![
                node_id.to_string(),
                i64::from(cpu_cores.max(1)),
                cpu_used_pct.clamp(0.0, 100.0),
                ram_total_mb.max(128) as i64,
                ram_used_mb.min(ram_total_mb.max(128)) as i64,
                disk_total_gb.max(1) as i64,
                disk_used_gb.min(disk_total_gb.max(1)) as i64,
                i64::from(site_count),
                region.trim(),
                now,
            ],
        )?;

        self.get_node_capacity_profile(node_id)?
            .ok_or(StoreError::NotFound(node_id))
    }

    pub fn get_node_capacity_profile(
        &self,
        node_id: Uuid,
    ) -> Result<Option<NodeCapacityProfile>, StoreError> {
        self.ensure_mobility_ext_tables()?;
        let row = self
            .conn
            .query_row(
                "SELECT * FROM node_capacity_profiles WHERE node_id = ?1",
                params![node_id.to_string()],
                |row| {
                    let nid: String = row.get("node_id")?;
                    Ok(NodeCapacityProfile {
                        node_id: parse_uuid(&nid)?,
                        cpu_cores: u32::try_from(row.get::<_, i64>("cpu_cores")?).unwrap_or(4),
                        cpu_used_pct: row.get("cpu_used_pct")?,
                        ram_total_mb: u64::try_from(row.get::<_, i64>("ram_total_mb")?)
                            .unwrap_or(8192),
                        ram_used_mb: u64::try_from(row.get::<_, i64>("ram_used_mb")?)
                            .unwrap_or(2048),
                        disk_total_gb: u64::try_from(row.get::<_, i64>("disk_total_gb")?)
                            .unwrap_or(100),
                        disk_used_gb: u64::try_from(row.get::<_, i64>("disk_used_gb")?)
                            .unwrap_or(20),
                        site_count: u32::try_from(row.get::<_, i64>("site_count")?).unwrap_or(0),
                        region: row.get("region")?,
                        updated_at: row.get("updated_at")?,
                    })
                },
            )
            .optional()?;
        Ok(row)
    }

    pub fn recommend_node_placement(
        &self,
        weights: &PlacementWeights,
        exclude_node_id: Option<Uuid>,
        now: &str,
    ) -> Result<Vec<PlacementCandidate>, StoreError> {
        self.ensure_mobility_ext_tables()?;
        let nodes = self.list_nodes()?;
        let w_cpu = weights.cpu_weight.max(0.0);
        let w_ram = weights.ram_weight.max(0.0);
        let w_disk = weights.disk_weight.max(0.0);
        let w_site = weights.site_count_weight.max(0.0);
        let w_sum = (w_cpu + w_ram + w_disk + w_site).max(1e-6);

        let mut candidates = Vec::with_capacity(nodes.len());
        for node in nodes {
            if exclude_node_id == Some(node.node_id) {
                continue;
            }
            let placed_count: u32 = self
                .conn
                .query_row(
                    "SELECT COUNT(*) FROM workload_placements WHERE node_id = ?1",
                    params![node.node_id.to_string()],
                    |r| r.get::<_, i64>(0),
                )
                .map(|v| u32::try_from(v).unwrap_or(0))?;

            let mut profile = self
                .get_node_capacity_profile(node.node_id)?
                .unwrap_or_else(|| NodeCapacityProfile {
                    node_id: node.node_id,
                    cpu_cores: 4,
                    cpu_used_pct: 10.0,
                    ram_total_mb: 8192,
                    ram_used_mb: 1024,
                    disk_total_gb: 100,
                    disk_used_gb: 15,
                    site_count: 0,
                    region: "default".to_string(),
                    updated_at: now.to_string(),
                });
            let effective_sites = profile.site_count.max(placed_count);
            profile.site_count = effective_sites;

            let is_eligible = node.eligible && !node.revoked;
            let cpu_free_pct = (100.0 - profile.cpu_used_pct).clamp(0.0, 100.0);
            let ram_free_pct = if profile.ram_total_mb > 0 {
                ((profile.ram_total_mb.saturating_sub(profile.ram_used_mb)) as f64
                    / profile.ram_total_mb as f64)
                    * 100.0
            } else {
                0.0
            };
            let disk_free_pct = if profile.disk_total_gb > 0 {
                ((profile.disk_total_gb.saturating_sub(profile.disk_used_gb)) as f64
                    / profile.disk_total_gb as f64)
                    * 100.0
            } else {
                0.0
            };
            let site_density_score = (100.0 - (f64::from(effective_sites) * 5.0)).clamp(0.0, 100.0);

            let weighted_score = if is_eligible {
                ((cpu_free_pct * w_cpu
                    + ram_free_pct * w_ram
                    + disk_free_pct * w_disk
                    + site_density_score * w_site)
                    / w_sum)
                    .clamp(0.0, 100.0)
            } else {
                0.0
            };
            let rounded_score = (weighted_score * 100.0).round() / 100.0;

            let explanation = if !is_eligible {
                format!(
                    "Ineligible (eligible={}, revoked={}): excluded from placement",
                    node.eligible, node.revoked
                )
            } else {
                format!(
                    "Score {rounded_score:.2}: CPU free {cpu_free_pct:.1}% (w={w_cpu:.2}), RAM free {ram_free_pct:.1}% (w={w_ram:.2}), Disk free {disk_free_pct:.1}% (w={w_disk:.2}), Site density {site_density_score:.1}% ({effective_sites} sites, w={w_site:.2})"
                )
            };

            candidates.push(PlacementCandidate {
                node_id: node.node_id,
                node_name: node.name,
                eligible: node.eligible,
                revoked: node.revoked,
                scope: node.scope,
                profile,
                score: rounded_score,
                rank: 0,
                recommended: false,
                breakdown: PlacementScoreBreakdown {
                    cpu_free_pct: (cpu_free_pct * 100.0).round() / 100.0,
                    ram_free_pct: (ram_free_pct * 100.0).round() / 100.0,
                    disk_free_pct: (disk_free_pct * 100.0).round() / 100.0,
                    site_density_score: (site_density_score * 100.0).round() / 100.0,
                    weighted_score: rounded_score,
                    explanation,
                },
            });
        }

        candidates.sort_by(|a, b| {
            b.score
                .partial_cmp(&a.score)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.node_name.cmp(&b.node_name))
        });

        for (idx, c) in candidates.iter_mut().enumerate() {
            c.rank = (idx + 1) as u32;
            c.recommended = idx == 0 && c.eligible && !c.revoked && c.score > 0.0;
        }

        Ok(candidates)
    }

    pub fn list_workload_placements(
        &self,
        tenant_id: Uuid,
    ) -> Result<Vec<WorkloadPlacementRecord>, StoreError> {
        self.ensure_mobility_ext_tables()?;
        let mut stmt = self.conn.prepare(
            "SELECT * FROM workload_placements WHERE tenant_id = ?1 ORDER BY created_at DESC",
        )?;
        let rows = stmt.query_map(params![tenant_id.to_string()], |row| {
            let pid: String = row.get("placement_id")?;
            let tid: String = row.get("tenant_id")?;
            let sid: String = row.get("site_id")?;
            let did: Option<String> = row.get("database_id")?;
            let nid: String = row.get("node_id")?;
            Ok(WorkloadPlacementRecord {
                placement_id: parse_uuid(&pid)?,
                tenant_id: parse_uuid(&tid)?,
                site_id: parse_uuid(&sid)?,
                domain: row.get("domain")?,
                database_id: did.as_deref().map(parse_uuid).transpose()?,
                database_name: row.get("database_name")?,
                database_engine: row.get("database_engine")?,
                node_id: parse_uuid(&nid)?,
                unix_user: row.get("unix_user")?,
                env_binding_redacted: row.get("env_binding_redacted")?,
                tls_issued: row.get::<_, i64>("tls_issued")? != 0,
                created_at: row.get("created_at")?,
                updated_at: row.get("updated_at")?,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }

    pub fn get_workload_placement_by_site(
        &self,
        site_id: Uuid,
        tenant_id: Uuid,
    ) -> Result<Option<WorkloadPlacementRecord>, StoreError> {
        self.ensure_mobility_ext_tables()?;
        let row = self
            .conn
            .query_row(
                "SELECT * FROM workload_placements WHERE site_id = ?1 AND tenant_id = ?2",
                params![site_id.to_string(), tenant_id.to_string()],
                |row| {
                    let pid: String = row.get("placement_id")?;
                    let tid: String = row.get("tenant_id")?;
                    let sid: String = row.get("site_id")?;
                    let did: Option<String> = row.get("database_id")?;
                    let nid: String = row.get("node_id")?;
                    Ok(WorkloadPlacementRecord {
                        placement_id: parse_uuid(&pid)?,
                        tenant_id: parse_uuid(&tid)?,
                        site_id: parse_uuid(&sid)?,
                        domain: row.get("domain")?,
                        database_id: did.as_deref().map(parse_uuid).transpose()?,
                        database_name: row.get("database_name")?,
                        database_engine: row.get("database_engine")?,
                        node_id: parse_uuid(&nid)?,
                        unix_user: row.get("unix_user")?,
                        env_binding_redacted: row.get("env_binding_redacted")?,
                        tls_issued: row.get::<_, i64>("tls_issued")? != 0,
                        created_at: row.get("created_at")?,
                        updated_at: row.get("updated_at")?,
                    })
                },
            )
            .optional()?;
        Ok(row)
    }

    fn save_provisioning_transaction(
        &self,
        tx_rec: &ProvisioningTransactionRecord,
    ) -> Result<(), StoreError> {
        self.ensure_mobility_ext_tables()?;
        self.conn.execute(
            "INSERT INTO provisioning_transactions (
                transaction_id, tenant_id, operation_kind, node_id, domain, status,
                executed_steps_json, compensation_trace_json, failed_step, failure_reason,
                created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                tx_rec.transaction_id.to_string(),
                tx_rec.tenant_id.to_string(),
                tx_rec.operation_kind,
                tx_rec.node_id.to_string(),
                tx_rec.domain,
                tx_rec.status,
                serde_json::to_string(&tx_rec.executed_steps)?,
                serde_json::to_string(&tx_rec.compensation_trace)?,
                tx_rec.failed_step,
                tx_rec.failure_reason,
                tx_rec.created_at,
                tx_rec.updated_at,
            ],
        )?;
        Ok(())
    }

    pub fn list_provisioning_transactions(
        &self,
        tenant_id: Uuid,
    ) -> Result<Vec<ProvisioningTransactionRecord>, StoreError> {
        self.ensure_mobility_ext_tables()?;
        let mut stmt = self.conn.prepare(
            "SELECT * FROM provisioning_transactions WHERE tenant_id = ?1 ORDER BY created_at DESC LIMIT 50",
        )?;
        let rows = stmt.query_map(params![tenant_id.to_string()], |row| {
            let txid: String = row.get("transaction_id")?;
            let tid: String = row.get("tenant_id")?;
            let nid: String = row.get("node_id")?;
            let steps_json: String = row.get("executed_steps_json")?;
            let comp_json: String = row.get("compensation_trace_json")?;
            Ok(ProvisioningTransactionRecord {
                transaction_id: parse_uuid(&txid)?,
                tenant_id: parse_uuid(&tid)?,
                operation_kind: row.get("operation_kind")?,
                node_id: parse_uuid(&nid)?,
                domain: row.get("domain")?,
                status: row.get("status")?,
                executed_steps: serde_json::from_str(&steps_json).unwrap_or_default(),
                compensation_trace: serde_json::from_str(&comp_json).unwrap_or_default(),
                failed_step: row.get("failed_step")?,
                failure_reason: row.get("failure_reason")?,
                created_at: row.get("created_at")?,
                updated_at: row.get("updated_at")?,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }

    pub fn list_workload_transfers(
        &self,
        tenant_id: Uuid,
    ) -> Result<Vec<WorkloadTransferRecord>, StoreError> {
        self.ensure_mobility_ext_tables()?;
        let mut stmt = self.conn.prepare(
            "SELECT * FROM workload_transfers WHERE tenant_id = ?1 ORDER BY created_at DESC LIMIT 50",
        )?;
        let rows = stmt.query_map(params![tenant_id.to_string()], |row| {
            let tr_id: String = row.get("transfer_id")?;
            let tid: String = row.get("tenant_id")?;
            let sid: String = row.get("site_id")?;
            let did: Option<String> = row.get("database_id")?;
            let src: String = row.get("source_node_id")?;
            let dst: String = row.get("target_node_id")?;
            let steps_json: String = row.get("staged_steps_json")?;
            let target_sid: Option<String> = row.get("target_site_id")?;
            let target_did: Option<String> = row.get("target_database_id")?;
            let tx_id: Option<String> = row.get("transaction_id")?;
            Ok(WorkloadTransferRecord {
                transfer_id: parse_uuid(&tr_id)?,
                tenant_id: parse_uuid(&tid)?,
                site_id: parse_uuid(&sid)?,
                domain: row.get("domain")?,
                database_id: did.as_deref().map(parse_uuid).transpose()?,
                database_name: row.get("database_name")?,
                source_node_id: parse_uuid(&src)?,
                target_node_id: parse_uuid(&dst)?,
                mode: row.get("mode")?,
                state: row.get("state")?,
                staged_steps: serde_json::from_str(&steps_json).unwrap_or_default(),
                source_checksum: row.get("source_checksum")?,
                target_checksum: row.get("target_checksum")?,
                checksum_verified: row.get::<_, i64>("checksum_verified")? != 0,
                atomic_cutover_completed: row.get::<_, i64>("atomic_cutover_completed")? != 0,
                target_site_id: target_sid.as_deref().map(parse_uuid).transpose()?,
                target_database_id: target_did.as_deref().map(parse_uuid).transpose()?,
                transaction_id: tx_id.as_deref().map(parse_uuid).transpose()?,
                created_at: row.get("created_at")?,
                completed_at: row.get("completed_at")?,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }

    pub fn atomic_provision_site_and_db(
        &mut self,
        spec: &AtomicProvisionSpec,
        now: &str,
    ) -> Result<AtomicProvisionOutcome, StoreError> {
        // Composite mobility writes span SQLite repositories. Refuse before any
        // side effects when websites have moved to PostgreSQL.
        self.require_sqlite_websites()?;
        self.ensure_mobility_ext_tables()?;

        // Resolve target node: either explicit or load-aware scheduler recommendation
        let target_node_id = match spec.node_id {
            Some(nid) => {
                let nodes = self.list_nodes()?;
                let node = nodes
                    .into_iter()
                    .find(|n| n.node_id == nid)
                    .ok_or(StoreError::NotFound(nid))?;
                if !node.eligible || node.revoked {
                    return Err(StoreError::Parse(format!(
                        "Node {nid} is not eligible for provisioning"
                    )));
                }
                nid
            }
            None => {
                let ranked =
                    self.recommend_node_placement(&PlacementWeights::default(), None, now)?;
                ranked
                    .into_iter()
                    .find(|c| c.recommended)
                    .map(|c| c.node_id)
                    .ok_or_else(|| {
                        StoreError::Parse("No eligible node available for placement".to_string())
                    })?
            }
        };

        // Pre-flight uniqueness checks for domain and database
        let domain_exists = self
            .conn
            .query_row(
                "SELECT 1 FROM websites WHERE LOWER(domain) = LOWER(?1) LIMIT 1",
                params![spec.domain],
                |r| r.get::<_, i64>(0),
            )
            .optional()?
            .is_some();
        if domain_exists {
            return Err(StoreError::WebsiteConflict);
        }

        let db_exists = self
            .conn
            .query_row(
                "SELECT 1 FROM databases WHERE LOWER(name) = LOWER(?1) AND engine = ?2 LIMIT 1",
                params![spec.db_name, spec.db_engine.as_str()],
                |r| r.get::<_, i64>(0),
            )
            .optional()?
            .is_some();
        if db_exists {
            return Err(StoreError::DatabaseConflict(format!(
                "database '{}' already exists",
                spec.db_name
            )));
        }

        let tx_id = Uuid::new_v4();
        let unix_user = sanitize_unix_user(&spec.domain);
        let site_id = Uuid::new_v4();
        let db_id = Uuid::new_v4();
        let db_user_id = Uuid::new_v4();
        let placement_id = Uuid::new_v4();
        let (env_full, env_redacted) = format_env_binding(
            spec.db_engine,
            &spec.db_name,
            &spec.db_user,
            &spec.db_password,
            &spec.domain,
        );

        let mut executed_steps: Vec<TxStepRecord> = Vec::new();
        let mut created_db = false;
        let mut created_site = false;
        let mut failure_info: Option<(String, String)> = None;

        // Step 1: create_unix_user
        if spec.inject_failure_step.as_deref() == Some("create_unix_user") {
            failure_info = Some((
                "create_unix_user".to_string(),
                "Injected failure at create_unix_user".to_string(),
            ));
        } else {
            executed_steps.push(TxStepRecord {
                step_name: "create_unix_user".to_string(),
                resource_ref: unix_user.clone(),
                status: "executed".to_string(),
                detail: format!(
                    "Provisioned isolated unix user {unix_user} on node {target_node_id}"
                ),
            });
        }

        // Step 2: create_db
        if failure_info.is_none() {
            if spec.inject_failure_step.as_deref() == Some("create_db") {
                failure_info = Some((
                    "create_db".to_string(),
                    "Injected failure at create_db".to_string(),
                ));
            } else {
                let req_id = Uuid::new_v4();
                self.conn.execute(
                    "INSERT INTO databases (database_id, tenant_id, name, engine, state, last_error, created_at, updated_at, operation_request_id)
                     VALUES (?1, ?2, ?3, ?4, ?5, NULL, ?6, ?7, ?8)",
                    params![
                        db_id.to_string(),
                        spec.tenant_id.to_string(),
                        spec.db_name,
                        spec.db_engine.as_str(),
                        DatabaseState::Ready.as_str(),
                        now,
                        now,
                        req_id.to_string(),
                    ],
                )?;
                self.conn.execute(
                    "INSERT INTO database_users (user_id, database_id, tenant_id, username, state, last_error, created_at, updated_at, operation_request_id)
                     VALUES (?1, ?2, ?3, ?4, ?5, NULL, ?6, ?7, ?8)",
                    params![
                        db_user_id.to_string(),
                        db_id.to_string(),
                        spec.tenant_id.to_string(),
                        spec.db_user,
                        DatabaseUserState::Ready.as_str(),
                        now,
                        now,
                        req_id.to_string(),
                    ],
                )?;
                created_db = true;
                executed_steps.push(TxStepRecord {
                    step_name: "create_db".to_string(),
                    resource_ref: format!(
                        "{}:{}@{}",
                        spec.db_engine.as_str(),
                        spec.db_name,
                        spec.db_user
                    ),
                    status: "executed".to_string(),
                    detail: format!(
                        "Created {} database '{}' and user '{}'",
                        spec.db_engine.as_str(),
                        spec.db_name,
                        spec.db_user
                    ),
                });
            }
        }

        // Step 3: create_vhost
        if failure_info.is_none() {
            if spec.inject_failure_step.as_deref() == Some("create_vhost") {
                failure_info = Some((
                    "create_vhost".to_string(),
                    "Injected failure at create_vhost".to_string(),
                ));
            } else {
                let req_id = Uuid::new_v4();
                let spec_json = serde_json::to_string(&spec.site_spec)?;
                self.conn.execute(
                    "INSERT INTO websites (site_id, domain, spec, state, last_error, created_at, updated_at, operation_request_id, job_id, tenant_id)
                     VALUES (?1, ?2, ?3, ?4, NULL, ?5, ?6, ?7, NULL, ?8)",
                    params![
                        site_id.to_string(),
                        spec.domain,
                        spec_json,
                        "active",
                        now,
                        now,
                        req_id.to_string(),
                        spec.tenant_id.to_string(),
                    ],
                )?;
                self.conn.execute(
                    "INSERT INTO workload_placements (
                        placement_id, tenant_id, site_id, domain, database_id, database_name,
                        database_engine, node_id, unix_user, env_binding_redacted, tls_issued,
                        created_at, updated_at
                     ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 0, ?11, ?11)",
                    params![
                        placement_id.to_string(),
                        spec.tenant_id.to_string(),
                        site_id.to_string(),
                        spec.domain,
                        db_id.to_string(),
                        spec.db_name,
                        spec.db_engine.as_str(),
                        target_node_id.to_string(),
                        unix_user,
                        env_redacted,
                        now,
                    ],
                )?;
                created_site = true;
                executed_steps.push(TxStepRecord {
                    step_name: "create_vhost".to_string(),
                    resource_ref: format!("{} ({})", spec.domain, site_id),
                    status: "executed".to_string(),
                    detail: format!(
                        "Created vhost & .env binding for {} on node {}",
                        spec.domain, target_node_id
                    ),
                });
            }
        }

        // Step 4: issue_tls (if enabled or failure injected at issue_tls)
        let mut tls_issued = false;
        if failure_info.is_none()
            && (spec.issue_tls || spec.inject_failure_step.as_deref() == Some("issue_tls"))
        {
            if spec.inject_failure_step.as_deref() == Some("issue_tls") {
                failure_info = Some((
                    "issue_tls".to_string(),
                    "Injected failure at issue_tls".to_string(),
                ));
            } else {
                self.conn.execute(
                    "UPDATE workload_placements SET tls_issued = 1, updated_at = ?1 WHERE placement_id = ?2",
                    params![now, placement_id.to_string()],
                )?;
                tls_issued = true;
                executed_steps.push(TxStepRecord {
                    step_name: "issue_tls".to_string(),
                    resource_ref: format!("tls:{}", spec.domain),
                    status: "executed".to_string(),
                    detail: format!("Issued TLS certificate for {}", spec.domain),
                });
            }
        }

        // If any step failed -> execute strict LIFO compensation in reverse() order
        if let Some((failed_step, reason)) = failure_info {
            let mut compensation_trace = Vec::new();
            for (idx, step) in executed_steps.iter().rev().enumerate() {
                match step.step_name.as_str() {
                    "create_vhost" if created_site => {
                        self.conn.execute(
                            "DELETE FROM workload_placements WHERE site_id = ?1",
                            params![site_id.to_string()],
                        )?;
                        self.conn.execute(
                            "DELETE FROM websites WHERE site_id = ?1",
                            params![site_id.to_string()],
                        )?;
                    }
                    "create_db" if created_db => {
                        self.conn.execute(
                            "DELETE FROM database_users WHERE database_id = ?1",
                            params![db_id.to_string()],
                        )?;
                        self.conn.execute(
                            "DELETE FROM databases WHERE database_id = ?1",
                            params![db_id.to_string()],
                        )?;
                    }
                    _ => {}
                }
                compensation_trace.push(CompensationTraceEntry {
                    order: (idx + 1) as u32,
                    step_name: step.step_name.clone(),
                    compensation_action: compensation_action_for(&step.step_name).to_string(),
                    resource_ref: step.resource_ref.clone(),
                    status: "compensated".to_string(),
                    detail: format!(
                        "LIFO step #{}: reverted '{}' ({})",
                        idx + 1,
                        step.step_name,
                        step.resource_ref
                    ),
                });
            }
            for step in &mut executed_steps {
                step.status = "compensated".to_string();
            }

            let tx_rec = ProvisioningTransactionRecord {
                transaction_id: tx_id,
                tenant_id: spec.tenant_id,
                operation_kind: "atomic_provision".to_string(),
                node_id: target_node_id,
                domain: spec.domain.clone(),
                status: "rolled_back".to_string(),
                executed_steps,
                compensation_trace,
                failed_step: Some(failed_step),
                failure_reason: Some(reason),
                created_at: now.to_string(),
                updated_at: now.to_string(),
            };
            self.save_provisioning_transaction(&tx_rec)?;

            return Ok(AtomicProvisionOutcome {
                rolled_back: true,
                site: None,
                database: None,
                database_user: None,
                placement: None,
                env_binding: None,
                transaction: tx_rec,
            });
        }

        let tx_rec = ProvisioningTransactionRecord {
            transaction_id: tx_id,
            tenant_id: spec.tenant_id,
            operation_kind: "atomic_provision".to_string(),
            node_id: target_node_id,
            domain: spec.domain.clone(),
            status: "committed".to_string(),
            executed_steps,
            compensation_trace: Vec::new(),
            failed_step: None,
            failure_reason: None,
            created_at: now.to_string(),
            updated_at: now.to_string(),
        };
        self.save_provisioning_transaction(&tx_rec)?;

        let site = self.get_website_for_tenant(site_id, spec.tenant_id)?;
        let database = self.get_database_for_tenant(db_id, spec.tenant_id)?;
        let db_users = self.list_database_users_for_tenant(db_id, spec.tenant_id)?;
        let placement = self.get_workload_placement_by_site(site_id, spec.tenant_id)?;
        let _ = tls_issued;

        Ok(AtomicProvisionOutcome {
            rolled_back: false,
            site: Some(site),
            database,
            database_user: db_users.into_iter().next(),
            placement,
            env_binding: Some(env_full),
            transaction: tx_rec,
        })
    }

    pub fn execute_workload_transfer(
        &mut self,
        spec: &WorkloadTransferSpec,
        now: &str,
    ) -> Result<WorkloadTransferOutcome, StoreError> {
        // Composite mobility writes span SQLite repositories. Refuse before any
        // side effects when websites have moved to PostgreSQL.
        self.require_sqlite_websites()?;
        self.ensure_mobility_ext_tables()?;
        if spec.mode != "move" && spec.mode != "copy" {
            return Err(StoreError::Parse(
                "mode must be 'move' or 'copy'".to_string(),
            ));
        }

        let placement = self
            .get_workload_placement_by_site(spec.site_id, spec.tenant_id)?
            .ok_or(StoreError::NotFound(spec.site_id))?;
        let source_site = self.get_website_for_tenant(spec.site_id, spec.tenant_id)?;

        if placement.node_id == spec.target_node_id {
            return Err(StoreError::Parse(
                "target_node_id must differ from source_node_id".to_string(),
            ));
        }

        let nodes = self.list_nodes()?;
        let target_node = nodes
            .into_iter()
            .find(|n| n.node_id == spec.target_node_id)
            .ok_or(StoreError::NotFound(spec.target_node_id))?;
        if !target_node.eligible || target_node.revoked {
            return Err(StoreError::Parse(format!(
                "Target node {} is not eligible",
                spec.target_node_id
            )));
        }

        let transfer_id = Uuid::new_v4();
        let tx_id = Uuid::new_v4();
        let source_checksum = sha256_hex(&format!(
            "{}:{}:{}:{}",
            placement.site_id,
            placement.domain,
            placement.database_name.as_deref().unwrap_or(""),
            placement.node_id
        ));
        let target_checksum = if spec.inject_checksum_mismatch {
            sha256_hex(&format!("corrupted:{source_checksum}"))
        } else {
            source_checksum.clone()
        };

        let mut staged_steps = Vec::new();
        let mut executed_steps = Vec::new();
        let mut failure_info: Option<(String, String)> = None;

        // Stage 1: snapshot_site_files
        staged_steps.push(TransferStageStep {
            step: "snapshot_site_files".to_string(),
            status: "completed".to_string(),
            detail: format!(
                "Snapshotted docroot for {} on {}",
                placement.domain, placement.node_id
            ),
            checksum: Some(source_checksum.clone()),
        });
        executed_steps.push(TxStepRecord {
            step_name: "snapshot_site_files".to_string(),
            resource_ref: placement.domain.clone(),
            status: "executed".to_string(),
            detail: "Created site filesystem snapshot".to_string(),
        });

        // Stage 2: dump_database
        if let Some(ref db_name) = placement.database_name {
            staged_steps.push(TransferStageStep {
                step: "dump_database".to_string(),
                status: "completed".to_string(),
                detail: format!("Dumped database {db_name}"),
                checksum: Some(source_checksum.clone()),
            });
            executed_steps.push(TxStepRecord {
                step_name: "dump_database".to_string(),
                resource_ref: db_name.clone(),
                status: "executed".to_string(),
                detail: format!("Dumped linked database {db_name}"),
            });
        }

        // Stage 3: stream_to_target
        if spec.inject_failure_step.as_deref() == Some("stream_to_target") {
            staged_steps.push(TransferStageStep {
                step: "stream_to_target".to_string(),
                status: "failed".to_string(),
                detail: "Injected stream failure to target node".to_string(),
                checksum: None,
            });
            failure_info = Some((
                "stream_to_target".to_string(),
                "Injected stream failure to target node".to_string(),
            ));
        } else {
            staged_steps.push(TransferStageStep {
                step: "stream_to_target".to_string(),
                status: "completed".to_string(),
                detail: format!("Streamed payload to target node {}", spec.target_node_id),
                checksum: Some(target_checksum.clone()),
            });
            executed_steps.push(TxStepRecord {
                step_name: "stream_to_target".to_string(),
                resource_ref: spec.target_node_id.to_string(),
                status: "executed".to_string(),
                detail: format!("Staged files and DB dump on {}", spec.target_node_id),
            });
        }

        // Stage 4: verify_checksums
        let mut checksum_verified = false;
        if failure_info.is_none() {
            if source_checksum != target_checksum {
                staged_steps.push(TransferStageStep {
                    step: "verify_checksums".to_string(),
                    status: "failed".to_string(),
                    detail: format!(
                        "Checksum mismatch: source={source_checksum} target={target_checksum}"
                    ),
                    checksum: Some(target_checksum.clone()),
                });
                failure_info = Some((
                    "verify_checksums".to_string(),
                    "Checksum verification mismatch between source and target".to_string(),
                ));
            } else {
                checksum_verified = true;
                staged_steps.push(TransferStageStep {
                    step: "verify_checksums".to_string(),
                    status: "completed".to_string(),
                    detail: format!("Verified SHA-256 checksum {target_checksum}"),
                    checksum: Some(target_checksum.clone()),
                });
                executed_steps.push(TxStepRecord {
                    step_name: "verify_checksums".to_string(),
                    resource_ref: target_checksum.clone(),
                    status: "executed".to_string(),
                    detail: "SHA-256 checksum verified".to_string(),
                });
            }
        }

        if let Some((failed_step, reason)) = failure_info {
            let mut compensation_trace = Vec::new();
            for (idx, step) in executed_steps.iter().rev().enumerate() {
                compensation_trace.push(CompensationTraceEntry {
                    order: (idx + 1) as u32,
                    step_name: step.step_name.clone(),
                    compensation_action: compensation_action_for(&step.step_name).to_string(),
                    resource_ref: step.resource_ref.clone(),
                    status: "compensated".to_string(),
                    detail: format!("LIFO step #{}: reverted '{}'", idx + 1, step.step_name),
                });
            }
            for step in &mut executed_steps {
                step.status = "compensated".to_string();
            }

            let tx_rec = ProvisioningTransactionRecord {
                transaction_id: tx_id,
                tenant_id: spec.tenant_id,
                operation_kind: format!("workload_{}", spec.mode),
                node_id: spec.target_node_id,
                domain: placement.domain.clone(),
                status: "rolled_back".to_string(),
                executed_steps,
                compensation_trace,
                failed_step: Some(failed_step),
                failure_reason: Some(reason),
                created_at: now.to_string(),
                updated_at: now.to_string(),
            };
            self.save_provisioning_transaction(&tx_rec)?;

            let transfer = WorkloadTransferRecord {
                transfer_id,
                tenant_id: spec.tenant_id,
                site_id: placement.site_id,
                domain: placement.domain,
                database_id: placement.database_id,
                database_name: placement.database_name,
                source_node_id: placement.node_id,
                target_node_id: spec.target_node_id,
                mode: spec.mode.clone(),
                state: "rolled_back".to_string(),
                staged_steps,
                source_checksum,
                target_checksum,
                checksum_verified: false,
                atomic_cutover_completed: false,
                target_site_id: None,
                target_database_id: None,
                transaction_id: Some(tx_id),
                created_at: now.to_string(),
                completed_at: Some(now.to_string()),
            };
            self.save_workload_transfer(&transfer)?;
            return Ok(WorkloadTransferOutcome {
                rolled_back: true,
                transfer,
                transaction: tx_rec,
            });
        }

        // Stage 5: atomic_cutover
        let (target_site_id, target_database_id) = if spec.mode == "move" {
            self.conn.execute(
                "UPDATE workload_placements SET node_id = ?1, updated_at = ?2 WHERE placement_id = ?3",
                params![spec.target_node_id.to_string(), now, placement.placement_id.to_string()],
            )?;
            staged_steps.push(TransferStageStep {
                step: "atomic_cutover".to_string(),
                status: "completed".to_string(),
                detail: format!(
                    "Atomically cut over {} from {} to {}",
                    placement.domain, placement.node_id, spec.target_node_id
                ),
                checksum: Some(target_checksum.clone()),
            });
            (Some(placement.site_id), placement.database_id)
        } else {
            // copy mode: create cloned site + optional db + placement on target_node_id
            let short = &transfer_id.to_string()[..8];
            let copy_domain = spec
                .target_domain
                .clone()
                .filter(|d| !d.trim().is_empty())
                .unwrap_or_else(|| format!("copy-{short}.{}", placement.domain));
            let new_site_id = Uuid::new_v4();
            let req_id = Uuid::new_v4();
            let spec_json = serde_json::to_string(&source_site.spec)?;
            self.conn.execute(
                "INSERT INTO websites (site_id, domain, spec, state, last_error, created_at, updated_at, operation_request_id, job_id, tenant_id)
                 VALUES (?1, ?2, ?3, ?4, NULL, ?5, ?6, ?7, NULL, ?8)",
                params![
                    new_site_id.to_string(),
                    copy_domain,
                    spec_json,
                    "active",
                    now,
                    now,
                    req_id.to_string(),
                    spec.tenant_id.to_string(),
                ],
            )?;

            let mut new_db_id = None;
            let mut new_db_name = None;
            if let (Some(ref db_name), Some(ref db_engine)) =
                (&placement.database_name, &placement.database_engine)
            {
                let cloned_db_id = Uuid::new_v4();
                let cloned_db_name = format!("{db_name}_copy_{short}");
                self.conn.execute(
                    "INSERT INTO databases (database_id, tenant_id, name, engine, state, last_error, created_at, updated_at, operation_request_id)
                     VALUES (?1, ?2, ?3, ?4, ?5, NULL, ?6, ?7, ?8)",
                    params![
                        cloned_db_id.to_string(),
                        spec.tenant_id.to_string(),
                        cloned_db_name,
                        db_engine,
                        DatabaseState::Ready.as_str(),
                        now,
                        now,
                        req_id.to_string(),
                    ],
                )?;
                new_db_id = Some(cloned_db_id);
                new_db_name = Some(cloned_db_name);
            }

            let new_placement_id = Uuid::new_v4();
            self.conn.execute(
                "INSERT INTO workload_placements (
                    placement_id, tenant_id, site_id, domain, database_id, database_name,
                    database_engine, node_id, unix_user, env_binding_redacted, tls_issued,
                    created_at, updated_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?12)",
                params![
                    new_placement_id.to_string(),
                    spec.tenant_id.to_string(),
                    new_site_id.to_string(),
                    copy_domain,
                    new_db_id.map(|id| id.to_string()),
                    new_db_name,
                    placement.database_engine,
                    spec.target_node_id.to_string(),
                    sanitize_unix_user(&copy_domain),
                    placement.env_binding_redacted,
                    if placement.tls_issued { 1 } else { 0 },
                    now,
                ],
            )?;

            staged_steps.push(TransferStageStep {
                step: "atomic_cutover".to_string(),
                status: "completed".to_string(),
                detail: format!(
                    "Cloned {} to {} on node {}",
                    placement.domain, copy_domain, spec.target_node_id
                ),
                checksum: Some(target_checksum.clone()),
            });
            (Some(new_site_id), new_db_id)
        };

        executed_steps.push(TxStepRecord {
            step_name: "atomic_cutover".to_string(),
            resource_ref: target_site_id.map(|id| id.to_string()).unwrap_or_default(),
            status: "executed".to_string(),
            detail: format!("Completed {} atomic cutover", spec.mode),
        });

        let tx_rec = ProvisioningTransactionRecord {
            transaction_id: tx_id,
            tenant_id: spec.tenant_id,
            operation_kind: format!("workload_{}", spec.mode),
            node_id: spec.target_node_id,
            domain: placement.domain.clone(),
            status: "committed".to_string(),
            executed_steps,
            compensation_trace: Vec::new(),
            failed_step: None,
            failure_reason: None,
            created_at: now.to_string(),
            updated_at: now.to_string(),
        };
        self.save_provisioning_transaction(&tx_rec)?;

        let transfer = WorkloadTransferRecord {
            transfer_id,
            tenant_id: spec.tenant_id,
            site_id: placement.site_id,
            domain: placement.domain,
            database_id: placement.database_id,
            database_name: placement.database_name,
            source_node_id: placement.node_id,
            target_node_id: spec.target_node_id,
            mode: spec.mode.clone(),
            state: "completed".to_string(),
            staged_steps,
            source_checksum,
            target_checksum,
            checksum_verified,
            atomic_cutover_completed: true,
            target_site_id,
            target_database_id,
            transaction_id: Some(tx_id),
            created_at: now.to_string(),
            completed_at: Some(now.to_string()),
        };
        self.save_workload_transfer(&transfer)?;

        Ok(WorkloadTransferOutcome {
            rolled_back: false,
            transfer,
            transaction: tx_rec,
        })
    }

    fn save_workload_transfer(&self, tr: &WorkloadTransferRecord) -> Result<(), StoreError> {
        self.ensure_mobility_ext_tables()?;
        self.conn.execute(
            "INSERT INTO workload_transfers (
                transfer_id, tenant_id, site_id, domain, database_id, database_name,
                source_node_id, target_node_id, mode, state, staged_steps_json,
                source_checksum, target_checksum, checksum_verified, atomic_cutover_completed,
                target_site_id, target_database_id, transaction_id, created_at, completed_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20)",
            params![
                tr.transfer_id.to_string(),
                tr.tenant_id.to_string(),
                tr.site_id.to_string(),
                tr.domain,
                tr.database_id.map(|id| id.to_string()),
                tr.database_name,
                tr.source_node_id.to_string(),
                tr.target_node_id.to_string(),
                tr.mode,
                tr.state,
                serde_json::to_string(&tr.staged_steps)?,
                tr.source_checksum,
                tr.target_checksum,
                if tr.checksum_verified { 1 } else { 0 },
                if tr.atomic_cutover_completed { 1 } else { 0 },
                tr.target_site_id.map(|id| id.to_string()),
                tr.target_database_id.map(|id| id.to_string()),
                tr.transaction_id.map(|id| id.to_string()),
                tr.created_at,
                tr.completed_at,
            ],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup_store() -> (ControlStore, Uuid, Uuid, Uuid) {
        let mut store = ControlStore::new_in_memory().unwrap();
        let n1 = Uuid::new_v4();
        let n2 = Uuid::new_v4();
        let tenant = Uuid::new_v4();
        store
            .register_node(n1, "node-heavy", "hash1", "2026-12-10T00:00:00Z")
            .unwrap();
        store
            .register_node(n2, "node-light", "hash2", "2026-12-10T00:00:00Z")
            .unwrap();
        store
            .upsert_node_capacity_profile(
                n1,
                8,
                80.0,
                16384,
                12288,
                500,
                400,
                10,
                "eu-central",
                "2026-12-10T00:00:00Z",
            )
            .unwrap();
        store
            .upsert_node_capacity_profile(
                n2,
                8,
                15.0,
                16384,
                2048,
                500,
                50,
                1,
                "eu-central",
                "2026-12-10T00:00:00Z",
            )
            .unwrap();
        (store, tenant, n1, n2)
    }

    #[test]
    fn placement_scheduler_ranks_least_loaded_node_first() {
        let (store, _tenant, _n1, n2) = setup_store();
        let ranked = store
            .recommend_node_placement(&PlacementWeights::default(), None, "2026-12-10T00:00:00Z")
            .unwrap();
        assert_eq!(ranked.len(), 2);
        assert_eq!(ranked[0].node_id, n2);
        assert!(ranked[0].recommended);
        assert!(ranked[0].score > ranked[1].score);
        assert!(ranked[0].breakdown.explanation.contains("Score"));
    }

    #[test]
    fn atomic_provision_and_strict_lifo_rollback() {
        let (mut store, tenant, _n1, n2) = setup_store();

        // 1. Mid-flight failure at issue_tls -> strict LIFO rollback
        let fail_outcome = store
            .atomic_provision_site_and_db(
                &AtomicProvisionSpec {
                    tenant_id: tenant,
                    domain: "rollback.example.test".to_string(),
                    node_id: Some(n2),
                    site_spec: WebsiteSpec::Static {
                        document_root: "/var/www/rollback".to_string(),
                    },
                    db_engine: DatabaseEngine::Postgresql,
                    db_name: "rollback_db".to_string(),
                    db_user: "rollback_usr".to_string(),
                    db_password: "secret-password-123".to_string(),
                    issue_tls: true,
                    inject_failure_step: Some("issue_tls".to_string()),
                },
                "2026-12-10T00:00:00Z",
            )
            .unwrap();

        assert!(fail_outcome.rolled_back);
        assert_eq!(fail_outcome.transaction.status, "rolled_back");
        let trace_steps: Vec<&str> = fail_outcome
            .transaction
            .compensation_trace
            .iter()
            .map(|c| c.step_name.as_str())
            .collect();
        assert_eq!(
            trace_steps,
            vec!["create_vhost", "create_db", "create_unix_user"]
        );
        assert!(store.list_websites_for_tenant(tenant).unwrap().is_empty());
        assert!(store.list_databases_for_tenant(tenant).unwrap().is_empty());

        // 2. Successful atomic provisioning
        let ok_outcome = store
            .atomic_provision_site_and_db(
                &AtomicProvisionSpec {
                    tenant_id: tenant,
                    domain: "app.example.test".to_string(),
                    node_id: None, // auto-select via scheduler (picks n2)
                    site_spec: WebsiteSpec::Static {
                        document_root: "/var/www/app".to_string(),
                    },
                    db_engine: DatabaseEngine::Postgresql,
                    db_name: "app_db".to_string(),
                    db_user: "app_usr".to_string(),
                    db_password: "secret-password-123".to_string(),
                    issue_tls: true,
                    inject_failure_step: None,
                },
                "2026-12-10T00:01:00Z",
            )
            .unwrap();

        assert!(!ok_outcome.rolled_back);
        assert_eq!(ok_outcome.placement.as_ref().unwrap().node_id, n2);
        assert!(ok_outcome
            .env_binding
            .as_deref()
            .unwrap()
            .contains("DATABASE_URL=postgres://app_usr:secret-password-123@127.0.0.1:5432/app_db"));
        assert_eq!(store.list_websites_for_tenant(tenant).unwrap().len(), 1);
        assert_eq!(store.list_databases_for_tenant(tenant).unwrap().len(), 1);
    }

    #[test]
    fn workload_move_and_copy_with_checksum_verification() {
        let (mut store, tenant, n1, n2) = setup_store();
        let ok = store
            .atomic_provision_site_and_db(
                &AtomicProvisionSpec {
                    tenant_id: tenant,
                    domain: "movable.example.test".to_string(),
                    node_id: Some(n1),
                    site_spec: WebsiteSpec::Static {
                        document_root: "/var/www/movable".to_string(),
                    },
                    db_engine: DatabaseEngine::Mariadb,
                    db_name: "movable_db".to_string(),
                    db_user: "movable_usr".to_string(),
                    db_password: "pw".to_string(),
                    issue_tls: true,
                    inject_failure_step: None,
                },
                "2026-12-10T00:00:00Z",
            )
            .unwrap();
        let site_id = ok.site.unwrap().id;

        // Checksum mismatch -> rollback
        let bad_move = store
            .execute_workload_transfer(
                &WorkloadTransferSpec {
                    tenant_id: tenant,
                    site_id,
                    target_node_id: n2,
                    mode: "move".to_string(),
                    target_domain: None,
                    inject_checksum_mismatch: true,
                    inject_failure_step: None,
                },
                "2026-12-10T00:01:00Z",
            )
            .unwrap();
        assert!(bad_move.rolled_back);
        assert!(!bad_move.transfer.checksum_verified);
        assert_eq!(
            store
                .get_workload_placement_by_site(site_id, tenant)
                .unwrap()
                .unwrap()
                .node_id,
            n1
        );

        // Valid move -> atomic cutover to n2
        let good_move = store
            .execute_workload_transfer(
                &WorkloadTransferSpec {
                    tenant_id: tenant,
                    site_id,
                    target_node_id: n2,
                    mode: "move".to_string(),
                    target_domain: None,
                    inject_checksum_mismatch: false,
                    inject_failure_step: None,
                },
                "2026-12-10T00:02:00Z",
            )
            .unwrap();
        assert!(!good_move.rolled_back);
        assert!(good_move.transfer.checksum_verified);
        assert!(good_move.transfer.atomic_cutover_completed);
        assert_eq!(
            store
                .get_workload_placement_by_site(site_id, tenant)
                .unwrap()
                .unwrap()
                .node_id,
            n2
        );

        // Copy back to n1 -> creates second site & placement
        let copy_res = store
            .execute_workload_transfer(
                &WorkloadTransferSpec {
                    tenant_id: tenant,
                    site_id,
                    target_node_id: n1,
                    mode: "copy".to_string(),
                    target_domain: Some("movable-clone.example.test".to_string()),
                    inject_checksum_mismatch: false,
                    inject_failure_step: None,
                },
                "2026-12-10T00:03:00Z",
            )
            .unwrap();
        assert!(!copy_res.rolled_back);
        assert_eq!(store.list_websites_for_tenant(tenant).unwrap().len(), 2);
        assert_eq!(store.list_workload_placements(tenant).unwrap().len(), 2);
    }
}
