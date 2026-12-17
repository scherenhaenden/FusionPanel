//! Explicitly activated node registry. Other repositories remain independent.
#![forbid(unsafe_code)]

use super::{invalid, PostgresControlStore, Result, SqliteReplication, Transaction, Uuid};
use crate::NodeRecord;
use rusqlite::{Connection, OptionalExtension, TransactionBehavior};

const FENCES: [(&str, &str); 3] = [
    ("_fp_nodes_fence_insert", "INSERT"),
    ("_fp_nodes_fence_update", "UPDATE"),
    ("_fp_nodes_fence_delete", "DELETE"),
];

fn fence_sql(name: &str, action: &str) -> String {
    format!("CREATE TRIGGER {name} BEFORE {action} ON nodes BEGIN SELECT RAISE(ABORT, 'node backend migrated to PostgreSQL'); END")
}

fn verify_fence(source: &Connection, expected: Uuid) -> Result<()> {
    let source_id: String = source.query_row(
        "SELECT source_id FROM _fp_nodes_fence WHERE singleton=1",
        [],
        |r| r.get(0),
    )?;
    if Uuid::parse_str(&source_id).ok() != Some(expected) {
        return Err(invalid("node source identity mismatch"));
    }
    for (name, action) in FENCES {
        let sql: Option<String> = source.query_row(
            "SELECT sql FROM sqlite_master WHERE type='trigger' AND name=?1 AND tbl_name='nodes'",
            [name], |r| r.get(0),
        ).optional()?;
        if sql.as_deref() != Some(fence_sql(name, action).as_str()) {
            return Err(invalid("node source fence is missing or changed"));
        }
    }
    Ok(())
}

fn node_row(row: postgres::Row) -> Result<NodeRecord> {
    Ok(NodeRecord {
        node_id: row.try_get(0)?,
        name: row.try_get(1)?,
        created_at: row.try_get(2)?,
        last_heartbeat: row.try_get(3)?,
        revoked: row.try_get(4)?,
        revoked_at: row.try_get(5)?,
        eligible: row.try_get(6)?,
        scope: row.try_get(7)?,
    })
}

impl PostgresControlStore {
    fn nodes_active(tx: &mut Transaction<'_>, source: Uuid) -> Result<()> {
        let active = tx
            .query_opt(
                "SELECT active FROM fp_nodes_state WHERE source_id=$1 FOR SHARE",
                &[&source],
            )?
            .is_some_and(|r| r.get::<_, bool>(0));
        if !active {
            return Err(invalid("PostgreSQL node backend is inactive"));
        }
        Ok(())
    }

    pub(crate) fn verify_nodes_source(&mut self, source: &Connection) -> Result<()> {
        verify_fence(source, self.source)?;
        let active = self
            .client
            .query_opt(
                "SELECT active FROM fp_nodes_state WHERE source_id=$1",
                &[&self.source],
            )?
            .is_some_and(|r| r.get::<_, bool>(0));
        if !active {
            return Err(invalid("PostgreSQL node backend is inactive"));
        }
        Ok(())
    }

    /// Return None while resources still use SQLite.
    pub(crate) fn node_tenant_known(&mut self, tenant: Uuid) -> Result<Option<bool>> {
        let active = self
            .client
            .query_opt(
                "SELECT resource_active FROM fp_replica_state WHERE source_id=$1",
                &[&self.source],
            )?
            .is_some_and(|row| row.get::<_, bool>(0));
        if !active {
            return Ok(None);
        }
        let exists = self.client.query_one(
            "SELECT EXISTS(SELECT 1 FROM fp_control_resources WHERE source_id=$1 AND tenant_id=$2)",
            &[&self.source, &tenant],
        )?.try_get(0)?;
        Ok(Some(exists))
    }

    pub(crate) fn node_register(
        &mut self,
        proposed: Uuid,
        name: &str,
        hash: &str,
        scope: &str,
        now: &str,
        tenant: Option<Uuid>,
    ) -> Result<Uuid> {
        let mut tx = self.client.transaction()?;
        Self::nodes_active(&mut tx, self.source)?;
        // Serialize registration and rotation for the same name.
        let lock_key = format!("{}:{}", self.source, name);
        tx.query_one(
            "SELECT pg_advisory_xact_lock(hashtextextended($1, 0))",
            &[&lock_key],
        )?;
        let existing = tx.query_opt(
            "SELECT node_id,revoked,tenant_id FROM fp_control_nodes WHERE source_id=$1 AND name=$2 FOR UPDATE",
            &[&self.source,&name],
        )?;
        let id = if let Some(row) = existing {
            let id: Uuid = row.try_get(0)?;
            let revoked: bool = row.try_get(1)?;
            let owner: Option<Uuid> = row.try_get(2)?;
            if revoked || owner != tenant {
                return Err(crate::StoreError::WebsiteConflict.into());
            }
            tx.execute(
                "UPDATE fp_control_nodes SET token_hash=$3,last_heartbeat=$4,scope=$5 WHERE source_id=$1 AND node_id=$2",
                &[&self.source,&id,&hash,&now,&scope],
            )?;
            id
        } else {
            tx.execute(
                "INSERT INTO fp_control_nodes(source_id,node_id,name,token_hash,created_at,last_heartbeat,revoked,eligible,scope,tenant_id)
                 VALUES($1,$2,$3,$4,$5,$5,FALSE,TRUE,$6,$7)",
                &[&self.source,&proposed,&name,&hash,&now,&scope,&tenant],
            )?;
            proposed
        };
        tx.commit()?;
        Ok(id)
    }

    pub(crate) fn node_list(&mut self, tenant: Option<Uuid>) -> Result<Vec<NodeRecord>> {
        let mut tx = self.client.transaction()?;
        Self::nodes_active(&mut tx, self.source)?;
        let rows = tx.query(
            "SELECT node_id,name,created_at,last_heartbeat,revoked,revoked_at,eligible,scope
             FROM fp_control_nodes WHERE source_id=$1 AND ($2::uuid IS NULL OR tenant_id=$2) ORDER BY created_at,node_id",
            &[&self.source,&tenant],
        )?;
        let nodes = rows.into_iter().map(node_row).collect::<Result<Vec<_>>>()?;
        tx.commit()?;
        Ok(nodes)
    }

    pub(crate) fn node_hash(&mut self, id: Uuid) -> Result<Option<String>> {
        let mut tx = self.client.transaction()?;
        Self::nodes_active(&mut tx, self.source)?;
        let hash = tx.query_opt(
            "SELECT token_hash FROM fp_control_nodes WHERE source_id=$1 AND node_id=$2 AND NOT revoked",
            &[&self.source,&id],
        )?.map(|r| r.get(0));
        tx.commit()?;
        Ok(hash)
    }

    pub(crate) fn node_tenant(&mut self, id: Uuid) -> Result<Option<Option<Uuid>>> {
        let mut tx = self.client.transaction()?;
        Self::nodes_active(&mut tx, self.source)?;
        let tenant = tx
            .query_opt(
                "SELECT tenant_id FROM fp_control_nodes WHERE source_id=$1 AND node_id=$2",
                &[&self.source, &id],
            )?
            .map(|r| r.get(0));
        tx.commit()?;
        Ok(tenant)
    }

    pub(crate) fn node_update(&mut self, id: Uuid, action: NodeUpdate<'_>) -> Result<bool> {
        let mut tx = self.client.transaction()?;
        Self::nodes_active(&mut tx, self.source)?;
        let changed = match action {
            NodeUpdate::Revoke(now) => tx.execute(
                "UPDATE fp_control_nodes SET revoked=TRUE,revoked_at=$3,eligible=FALSE WHERE source_id=$1 AND node_id=$2",
                &[&self.source,&id,&now],
            )?,
            NodeUpdate::Eligibility(eligible,scope) => tx.execute(
                "UPDATE fp_control_nodes SET eligible=$3,scope=COALESCE($4,scope) WHERE source_id=$1 AND node_id=$2 AND NOT revoked",
                &[&self.source,&id,&eligible,&scope],
            )?,
            NodeUpdate::Touch(now) => tx.execute(
                "UPDATE fp_control_nodes SET last_heartbeat=$3 WHERE source_id=$1 AND node_id=$2 AND NOT revoked",
                &[&self.source,&id,&now],
            )?,
            NodeUpdate::AuthenticatedTouch(hash,now) => tx.execute(
                "UPDATE fp_control_nodes SET last_heartbeat=$4 WHERE source_id=$1 AND node_id=$2 AND token_hash=$3 AND NOT revoked",
                &[&self.source,&id,&hash,&now],
            )?,
            NodeUpdate::Tenant(tenant) => tx.execute(
                "UPDATE fp_control_nodes SET tenant_id=$3 WHERE source_id=$1 AND node_id=$2",
                &[&self.source,&id,&tenant],
            )?,
        };
        tx.commit()?;
        Ok(changed == 1)
    }
}

pub(crate) enum NodeUpdate<'a> {
    Revoke(&'a str),
    Eligibility(bool, Option<&'a str>),
    Touch(&'a str),
    AuthenticatedTouch(&'a str, &'a str),
    Tenant(Option<Uuid>),
}

impl SqliteReplication {
    /// Fence SQLite nodes, rebuild the typed registry, and activate it in PostgreSQL.
    /// A failed destination commit leaves the source fenced and can be retried.
    pub fn activate_nodes(&mut self, target: &mut PostgresControlStore) -> Result<()> {
        if self.source_id != target.source {
            return Err(invalid("source ID mismatch"));
        }
        let mut pg = target.client.transaction()?;
        pg.execute(
            "INSERT INTO fp_nodes_state(source_id,active) VALUES($1,FALSE) ON CONFLICT DO NOTHING",
            &[&self.source_id],
        )?;
        let active: bool = pg
            .query_one(
                "SELECT active FROM fp_nodes_state WHERE source_id=$1 FOR UPDATE",
                &[&self.source_id],
            )?
            .try_get(0)?;
        if active {
            verify_fence(&self.source, self.source_id)?;
            pg.commit()?;
            return Ok(());
        }
        let fence = self
            .source
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        // Validate identities before committing an irreversible write fence.
        let mut ids = std::collections::HashSet::new();
        let mut names = std::collections::HashSet::new();
        {
            let mut statement = fence.prepare("SELECT node_id,name,tenant_id FROM nodes")?;
            let mut rows = statement.query([])?;
            while let Some(row) = rows.next()? {
                let id = Uuid::parse_str(&row.get::<_, String>(0)?)
                    .map_err(|_| invalid("invalid node ID"))?;
                let name: String = row.get(1)?;
                let tenant: Option<String> = row.get(2)?;
                if !ids.insert(id)
                    || !names.insert(name)
                    || tenant
                        .as_ref()
                        .is_some_and(|value| Uuid::parse_str(value).is_err())
                {
                    return Err(invalid("duplicate or invalid node identity"));
                }
            }
        }
        fence.execute_batch(
            "CREATE TABLE IF NOT EXISTS _fp_nodes_fence (
            singleton INTEGER PRIMARY KEY CHECK(singleton=1), source_id TEXT NOT NULL
        );",
        )?;
        fence.execute(
            "INSERT OR IGNORE INTO _fp_nodes_fence VALUES(1,?1)",
            [self.source_id.to_string()],
        )?;
        for (name, action) in FENCES {
            fence.execute_batch(&fence_sql(name, action).replacen(
                "CREATE TRIGGER ",
                "CREATE TRIGGER IF NOT EXISTS ",
                1,
            ))?;
        }
        verify_fence(&fence, self.source_id)?;
        fence.commit()?;
        // REPLACE can omit DELETE triggers. Rebuild from the frozen source.
        let snapshot = self.source.transaction()?;
        verify_fence(&snapshot, self.source_id)?;
        pg.execute(
            "DELETE FROM fp_control_nodes WHERE source_id=$1",
            &[&self.source_id],
        )?;
        {
            let mut statement = snapshot.prepare(
                "SELECT node_id,name,token_hash,created_at,last_heartbeat,revoked,revoked_at,eligible,scope,tenant_id FROM nodes",
            )?;
            let mut rows = statement.query([])?;
            while let Some(row) = rows.next()? {
                let id = Uuid::parse_str(&row.get::<_, String>(0)?)
                    .map_err(|_| invalid("invalid node ID"))?;
                let tenant: Option<String> = row.get(9)?;
                let tenant = tenant
                    .map(|s| Uuid::parse_str(&s).map_err(|_| invalid("invalid node tenant")))
                    .transpose()?;
                pg.execute(
                    "INSERT INTO fp_control_nodes(source_id,node_id,name,token_hash,created_at,last_heartbeat,revoked,revoked_at,eligible,scope,tenant_id)
                     VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)",
                    &[&self.source_id,&id,&row.get::<_,String>(1)?,&row.get::<_,String>(2)?,
                      &row.get::<_,String>(3)?,&row.get::<_,String>(4)?,&row.get::<_,bool>(5)?,
                      &row.get::<_,Option<String>>(6)?,&row.get::<_,bool>(7)?,&row.get::<_,String>(8)?,&tenant],
                )?;
            }
        }
        pg.execute(
            "UPDATE fp_nodes_state SET active=TRUE WHERE source_id=$1",
            &[&self.source_id],
        )?;
        pg.commit()?;
        snapshot.commit()?;
        Ok(())
    }
}
