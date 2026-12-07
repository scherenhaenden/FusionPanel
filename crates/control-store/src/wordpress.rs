#![forbid(unsafe_code)]

use crate::{ControlStore, StoreError};
use rusqlite::{params, OptionalExtension, Row, Transaction};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum WordPressState {
    Provisioning,
    Active,
    Updating,
    Restoring,
    Failed,
    Deleted,
}

impl WordPressState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Provisioning => "provisioning",
            Self::Active => "active",
            Self::Updating => "updating",
            Self::Restoring => "restoring",
            Self::Failed => "failed",
            Self::Deleted => "deleted",
        }
    }

    pub fn parse(value: &str) -> Result<Self, StoreError> {
        match value {
            "provisioning" => Ok(Self::Provisioning),
            "active" => Ok(Self::Active),
            "updating" => Ok(Self::Updating),
            "restoring" => Ok(Self::Restoring),
            "failed" => Ok(Self::Failed),
            "deleted" => Ok(Self::Deleted),
            other => Err(StoreError::Parse(format!(
                "unknown wordpress state '{other}'"
            ))),
        }
    }

    pub fn is_in_progress(self) -> bool {
        matches!(self, Self::Provisioning | Self::Updating | Self::Restoring)
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum WordPressOperation {
    Install,
    Update,
    Delete,
}

impl WordPressOperation {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Install => "install",
            Self::Update => "update",
            Self::Delete => "delete",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct WordPressInstanceRecord {
    pub instance_id: Uuid,
    pub tenant_id: String,
    pub node_id: Uuid,
    pub site_id: Uuid,
    pub database_id: Uuid,
    pub domain: String,
    pub title: String,
    pub admin_user: String,
    pub admin_email: String,
    pub runtime_version: String,
    pub container_image: String,
    pub container_name: String,
    pub host_port: u16,
    pub state: WordPressState,
    pub last_restore_point_id: Option<Uuid>,
    pub wp_admin_url: Option<String>,
    pub last_error: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub operation_request_id: Uuid,
    pub job_id: Option<Uuid>,
}

#[derive(Debug, Clone)]
pub struct NewWordPressInstallSpec {
    pub instance_id: Uuid,
    pub tenant_id: String,
    pub node_id: Uuid,
    pub site_id: Uuid,
    pub database_id: Uuid,
    pub domain: String,
    pub title: String,
    pub admin_user: String,
    pub admin_email: String,
    pub runtime_version: String,
    pub container_image: String,
    pub container_name: String,
    pub host_port: u16,
    pub request_id: Uuid,
    pub job_id: Uuid,
}

#[derive(Debug, Clone)]
pub struct UpdateWordPressSpec {
    pub tenant_id: String,
    pub instance_id: Uuid,
    pub target_version: String,
    pub target_image: String,
    pub restore_point_id: Uuid,
    pub request_id: Uuid,
    pub job_id: Uuid,
}

#[derive(Debug, Clone)]
pub struct WordPressReservation {
    pub instance: WordPressInstanceRecord,
    pub job_id: Uuid,
    pub replayed: bool,
}

fn parse_uuid(raw: String, field: &str) -> Result<Uuid, StoreError> {
    Uuid::parse_str(&raw).map_err(|e| StoreError::Parse(format!("invalid {field} '{raw}': {e}")))
}

fn row_to_instance(row: &Row<'_>) -> Result<WordPressInstanceRecord, rusqlite::Error> {
    let instance_id_raw: String = row.get("instance_id")?;
    let node_id_raw: String = row.get("node_id")?;
    let site_id_raw: String = row.get("site_id")?;
    let database_id_raw: String = row.get("database_id")?;
    let state_raw: String = row.get("state")?;
    let restore_raw: Option<String> = row.get("last_restore_point_id")?;
    let req_raw: String = row.get("operation_request_id")?;
    let job_raw: Option<String> = row.get("job_id")?;
    let host_port: i64 = row.get("host_port")?;

    let to_err = |msg: String| {
        rusqlite::Error::FromSqlConversionFailure(
            0,
            rusqlite::types::Type::Text,
            Box::new(std::io::Error::new(std::io::ErrorKind::InvalidData, msg)),
        )
    };

    Ok(WordPressInstanceRecord {
        instance_id: parse_uuid(instance_id_raw, "instance_id")
            .map_err(|e| to_err(e.to_string()))?,
        tenant_id: row.get("tenant_id")?,
        node_id: parse_uuid(node_id_raw, "node_id").map_err(|e| to_err(e.to_string()))?,
        site_id: parse_uuid(site_id_raw, "site_id").map_err(|e| to_err(e.to_string()))?,
        database_id: parse_uuid(database_id_raw, "database_id")
            .map_err(|e| to_err(e.to_string()))?,
        domain: row.get("domain")?,
        title: row.get("title")?,
        admin_user: row.get("admin_user")?,
        admin_email: row.get("admin_email")?,
        runtime_version: row.get("runtime_version")?,
        container_image: row.get("container_image")?,
        container_name: row.get("container_name")?,
        host_port: u16::try_from(host_port).map_err(|_| to_err("invalid host_port".into()))?,
        state: WordPressState::parse(&state_raw).map_err(|e| to_err(e.to_string()))?,
        last_restore_point_id: restore_raw
            .map(|r| parse_uuid(r, "last_restore_point_id"))
            .transpose()
            .map_err(|e| to_err(e.to_string()))?,
        wp_admin_url: row.get("wp_admin_url")?,
        last_error: row.get("last_error")?,
        created_at: row.get("created_at")?,
        updated_at: row.get("updated_at")?,
        operation_request_id: parse_uuid(req_raw, "operation_request_id")
            .map_err(|e| to_err(e.to_string()))?,
        job_id: job_raw
            .map(|j| parse_uuid(j, "job_id"))
            .transpose()
            .map_err(|e| to_err(e.to_string()))?,
    })
}

fn load_instance_tx(
    tx: &Transaction<'_>,
    instance_id: Uuid,
) -> Result<Option<WordPressInstanceRecord>, StoreError> {
    tx.query_row(
        "SELECT * FROM wordpress_instances WHERE instance_id = ?1",
        params![instance_id.to_string()],
        row_to_instance,
    )
    .optional()
    .map_err(StoreError::from)
}

fn check_operation_idempotency(
    tx: &Transaction<'_>,
    idempotency_key: &str,
    fingerprint: &str,
    tenant_id: &str,
    operation: WordPressOperation,
) -> Result<Option<(Uuid, Uuid)>, StoreError> {
    let existing: Option<(String, String, String, String, String)> = tx
        .query_row(
            "SELECT fingerprint, tenant_id, operation, instance_id, job_id
             FROM wordpress_operations WHERE idempotency_key = ?1",
            params![idempotency_key],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                ))
            },
        )
        .optional()?;

    if let Some((stored_fp, stored_tenant, stored_op, inst_raw, job_raw)) = existing {
        if stored_tenant != tenant_id || stored_fp != fingerprint || stored_op != operation.as_str()
        {
            return Err(StoreError::IdempotencyConflict);
        }
        return Ok(Some((
            parse_uuid(inst_raw, "instance_id")?,
            parse_uuid(job_raw, "job_id")?,
        )));
    }
    Ok(None)
}

impl ControlStore {
    pub fn list_wordpress_instances(
        &self,
        tenant_id: &str,
    ) -> Result<Vec<WordPressInstanceRecord>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT * FROM wordpress_instances
             WHERE tenant_id = ?1 AND state != 'deleted'
             ORDER BY created_at DESC",
        )?;
        let rows = stmt.query_map(params![tenant_id], row_to_instance)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }

    pub fn get_wordpress_instance(
        &self,
        tenant_id: &str,
        instance_id: Uuid,
    ) -> Result<Option<WordPressInstanceRecord>, StoreError> {
        let record = self
            .conn
            .query_row(
                "SELECT * FROM wordpress_instances WHERE instance_id = ?1 AND tenant_id = ?2",
                params![instance_id.to_string(), tenant_id],
                row_to_instance,
            )
            .optional()?;
        Ok(record)
    }

    pub fn reserve_wordpress_install(
        &mut self,
        idempotency_key: &str,
        fingerprint: &str,
        spec: NewWordPressInstallSpec,
        now: &str,
    ) -> Result<WordPressReservation, StoreError> {
        let tx = self.conn.transaction()?;
        if let Some((inst_id, job_id)) = check_operation_idempotency(
            &tx,
            idempotency_key,
            fingerprint,
            &spec.tenant_id,
            WordPressOperation::Install,
        )? {
            let instance = load_instance_tx(&tx, inst_id)?.ok_or(StoreError::NotFound(inst_id))?;
            tx.commit()?;
            return Ok(WordPressReservation {
                instance,
                job_id,
                replayed: true,
            });
        }

        let domain_taken: Option<String> = tx
            .query_row(
                "SELECT instance_id FROM wordpress_instances
                 WHERE domain = ?1 AND state != 'deleted'",
                params![spec.domain],
                |row| row.get(0),
            )
            .optional()?;
        if domain_taken.is_some() {
            return Err(StoreError::WebsiteConflict);
        }

        tx.execute(
            "INSERT INTO wordpress_instances (
                instance_id, tenant_id, node_id, site_id, database_id,
                domain, title, admin_user, admin_email, runtime_version,
                container_image, container_name, host_port, state,
                last_restore_point_id, wp_admin_url, last_error,
                created_at, updated_at, operation_request_id, job_id
             ) VALUES (
                ?1, ?2, ?3, ?4, ?5,
                ?6, ?7, ?8, ?9, ?10,
                ?11, ?12, ?13, ?14,
                NULL, NULL, NULL,
                ?15, ?15, ?16, ?17
             )",
            params![
                spec.instance_id.to_string(),
                spec.tenant_id,
                spec.node_id.to_string(),
                spec.site_id.to_string(),
                spec.database_id.to_string(),
                spec.domain,
                spec.title,
                spec.admin_user,
                spec.admin_email,
                spec.runtime_version,
                spec.container_image,
                spec.container_name,
                i64::from(spec.host_port),
                WordPressState::Provisioning.as_str(),
                now,
                spec.request_id.to_string(),
                spec.job_id.to_string(),
            ],
        )?;

        tx.execute(
            "INSERT INTO wordpress_operations (
                idempotency_key, fingerprint, tenant_id, instance_id, operation, job_id, created_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                idempotency_key,
                fingerprint,
                spec.tenant_id,
                spec.instance_id.to_string(),
                WordPressOperation::Install.as_str(),
                spec.job_id.to_string(),
                now,
            ],
        )?;

        let instance = load_instance_tx(&tx, spec.instance_id)?
            .ok_or(StoreError::NotFound(spec.instance_id))?;
        tx.commit()?;
        Ok(WordPressReservation {
            instance,
            job_id: spec.job_id,
            replayed: false,
        })
    }

    pub fn reserve_wordpress_update(
        &mut self,
        idempotency_key: &str,
        fingerprint: &str,
        spec: UpdateWordPressSpec,
        now: &str,
    ) -> Result<WordPressReservation, StoreError> {
        let tx = self.conn.transaction()?;
        if let Some((inst_id, job_id)) = check_operation_idempotency(
            &tx,
            idempotency_key,
            fingerprint,
            &spec.tenant_id,
            WordPressOperation::Update,
        )? {
            let instance = load_instance_tx(&tx, inst_id)?.ok_or(StoreError::NotFound(inst_id))?;
            tx.commit()?;
            return Ok(WordPressReservation {
                instance,
                job_id,
                replayed: true,
            });
        }

        let current = load_instance_tx(&tx, spec.instance_id)?
            .ok_or(StoreError::NotFound(spec.instance_id))?;
        if current.tenant_id != spec.tenant_id {
            return Err(StoreError::NotFound(spec.instance_id));
        }
        if current.state.is_in_progress() {
            return Err(StoreError::WebsiteOperationInProgress);
        }
        if current.state == WordPressState::Deleted {
            return Err(StoreError::WebsiteConflict);
        }

        tx.execute(
            "UPDATE wordpress_instances
             SET state = ?1, last_restore_point_id = ?2, last_error = NULL,
                 updated_at = ?3, operation_request_id = ?4, job_id = ?5
             WHERE instance_id = ?6",
            params![
                WordPressState::Updating.as_str(),
                spec.restore_point_id.to_string(),
                now,
                spec.request_id.to_string(),
                spec.job_id.to_string(),
                spec.instance_id.to_string(),
            ],
        )?;

        tx.execute(
            "INSERT INTO wordpress_operations (
                idempotency_key, fingerprint, tenant_id, instance_id, operation, job_id, created_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                idempotency_key,
                fingerprint,
                spec.tenant_id,
                spec.instance_id.to_string(),
                WordPressOperation::Update.as_str(),
                spec.job_id.to_string(),
                now,
            ],
        )?;

        let instance = load_instance_tx(&tx, spec.instance_id)?
            .ok_or(StoreError::NotFound(spec.instance_id))?;
        tx.commit()?;
        Ok(WordPressReservation {
            instance,
            job_id: spec.job_id,
            replayed: false,
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub fn reserve_wordpress_delete(
        &mut self,
        idempotency_key: &str,
        fingerprint: &str,
        tenant_id: &str,
        instance_id: Uuid,
        request_id: Uuid,
        job_id: Uuid,
        now: &str,
    ) -> Result<WordPressReservation, StoreError> {
        let tx = self.conn.transaction()?;
        if let Some((inst_id, existing_job_id)) = check_operation_idempotency(
            &tx,
            idempotency_key,
            fingerprint,
            tenant_id,
            WordPressOperation::Delete,
        )? {
            let instance = load_instance_tx(&tx, inst_id)?.ok_or(StoreError::NotFound(inst_id))?;
            tx.commit()?;
            return Ok(WordPressReservation {
                instance,
                job_id: existing_job_id,
                replayed: true,
            });
        }

        let current =
            load_instance_tx(&tx, instance_id)?.ok_or(StoreError::NotFound(instance_id))?;
        if current.tenant_id != tenant_id {
            return Err(StoreError::NotFound(instance_id));
        }
        if current.state.is_in_progress() {
            return Err(StoreError::WebsiteOperationInProgress);
        }

        tx.execute(
            "UPDATE wordpress_instances
             SET updated_at = ?1, operation_request_id = ?2, job_id = ?3
             WHERE instance_id = ?4",
            params![
                now,
                request_id.to_string(),
                job_id.to_string(),
                instance_id.to_string(),
            ],
        )?;

        tx.execute(
            "INSERT INTO wordpress_operations (
                idempotency_key, fingerprint, tenant_id, instance_id, operation, job_id, created_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                idempotency_key,
                fingerprint,
                tenant_id,
                instance_id.to_string(),
                WordPressOperation::Delete.as_str(),
                job_id.to_string(),
                now,
            ],
        )?;

        let instance =
            load_instance_tx(&tx, instance_id)?.ok_or(StoreError::NotFound(instance_id))?;
        tx.commit()?;
        Ok(WordPressReservation {
            instance,
            job_id,
            replayed: false,
        })
    }

    pub fn update_wordpress_pending_job_id(
        &mut self,
        instance_id: Uuid,
        old_job_id: Uuid,
        new_job_id: Uuid,
    ) -> Result<(), StoreError> {
        let tx = self.conn.transaction()?;
        tx.execute(
            "UPDATE wordpress_instances SET job_id = ?1 WHERE instance_id = ?2 AND job_id = ?3",
            params![
                new_job_id.to_string(),
                instance_id.to_string(),
                old_job_id.to_string()
            ],
        )?;
        tx.execute(
            "UPDATE wordpress_operations SET job_id = ?1 WHERE instance_id = ?2 AND job_id = ?3",
            params![
                new_job_id.to_string(),
                instance_id.to_string(),
                old_job_id.to_string()
            ],
        )?;
        tx.commit()?;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn complete_wordpress_job(
        &mut self,
        job_id: Uuid,
        succeeded: bool,
        runtime_version: Option<&str>,
        container_image: Option<&str>,
        restore_point_id: Option<Uuid>,
        wp_admin_url: Option<&str>,
        rolled_back: bool,
        error_text: Option<&str>,
        now: &str,
    ) -> Result<Option<WordPressInstanceRecord>, StoreError> {
        let tx = self.conn.transaction()?;
        let op_row: Option<(String, String)> = tx
            .query_row(
                "SELECT instance_id, operation FROM wordpress_operations WHERE job_id = ?1",
                params![job_id.to_string()],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        let Some((inst_raw, op_name)) = op_row else {
            return Ok(None);
        };
        let instance_id = parse_uuid(inst_raw, "instance_id")?;
        let current = load_instance_tx(&tx, instance_id)?;
        let Some(current) = current else {
            return Ok(None);
        };
        if current.job_id != Some(job_id) {
            // Out-of-order completion for an older job.
            return Ok(Some(current));
        }

        let new_state = match (op_name.as_str(), succeeded, rolled_back) {
            ("delete", true, _) => WordPressState::Deleted,
            ("update", false, true) => WordPressState::Active,
            (_, true, _) => WordPressState::Active,
            (_, false, _) => WordPressState::Failed,
        };

        let next_version = runtime_version
            .filter(|_| succeeded)
            .unwrap_or(&current.runtime_version);
        let next_image = container_image
            .filter(|_| succeeded)
            .unwrap_or(&current.container_image);
        let next_restore = restore_point_id.or(current.last_restore_point_id);
        let next_admin_url = wp_admin_url.or(current.wp_admin_url.as_deref());

        tx.execute(
            "UPDATE wordpress_instances
             SET state = ?1, runtime_version = ?2, container_image = ?3,
                 last_restore_point_id = ?4, wp_admin_url = ?5,
                 last_error = ?6, updated_at = ?7
             WHERE instance_id = ?8",
            params![
                new_state.as_str(),
                next_version,
                next_image,
                next_restore.map(|u| u.to_string()),
                next_admin_url,
                error_text,
                now,
                instance_id.to_string(),
            ],
        )?;

        let updated = load_instance_tx(&tx, instance_id)?;
        tx.commit()?;
        Ok(updated)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wordpress_install_update_rollback_and_tenant_isolation() {
        let mut store = ControlStore::new_in_memory().unwrap();
        let node_id = Uuid::new_v4();
        let site_id = Uuid::new_v4();
        let db_id = Uuid::new_v4();
        let inst_id = Uuid::new_v4();
        let job_1 = Uuid::new_v4();

        let res = store
            .reserve_wordpress_install(
                "wp-inst-1",
                "fp-1",
                NewWordPressInstallSpec {
                    instance_id: inst_id,
                    tenant_id: "tenant-a".to_string(),
                    node_id,
                    site_id,
                    database_id: db_id,
                    domain: "blog.example.test".to_string(),
                    title: "Example Blog".to_string(),
                    admin_user: "wpadmin".to_string(),
                    admin_email: "admin@example.test".to_string(),
                    runtime_version: "6.6.2".to_string(),
                    container_image: "php:8.2-fpm-alpine".to_string(),
                    container_name: "wp-blog".to_string(),
                    host_port: 18080,
                    request_id: Uuid::new_v4(),
                    job_id: job_1,
                },
                "2026-12-05T10:00:00Z",
            )
            .unwrap();
        assert!(!res.replayed);
        assert_eq!(res.instance.state, WordPressState::Provisioning);

        // Idempotent replay
        let replay = store
            .reserve_wordpress_install(
                "wp-inst-1",
                "fp-1",
                NewWordPressInstallSpec {
                    instance_id: Uuid::new_v4(),
                    tenant_id: "tenant-a".to_string(),
                    node_id,
                    site_id,
                    database_id: db_id,
                    domain: "blog.example.test".to_string(),
                    title: "Example Blog".to_string(),
                    admin_user: "wpadmin".to_string(),
                    admin_email: "admin@example.test".to_string(),
                    runtime_version: "6.6.2".to_string(),
                    container_image: "php:8.2-fpm-alpine".to_string(),
                    container_name: "wp-blog".to_string(),
                    host_port: 18080,
                    request_id: Uuid::new_v4(),
                    job_id: Uuid::new_v4(),
                },
                "2026-12-05T10:00:01Z",
            )
            .unwrap();
        assert!(replay.replayed);
        assert_eq!(replay.job_id, job_1);

        // Tenant isolation
        assert!(store
            .get_wordpress_instance("tenant-b", inst_id)
            .unwrap()
            .is_none());

        // Complete install
        let done = store
            .complete_wordpress_job(
                job_1,
                true,
                Some("6.6.2"),
                None,
                None,
                Some("https://blog.example.test/wp-admin/"),
                false,
                None,
                "2026-12-05T10:00:10Z",
            )
            .unwrap()
            .unwrap();
        assert_eq!(done.state, WordPressState::Active);

        // Failed update with rollback retains 6.6.2 and returns to Active
        let job_2 = Uuid::new_v4();
        let rp_id = Uuid::new_v4();
        store
            .reserve_wordpress_update(
                "wp-upd-1",
                "fp-upd-1",
                UpdateWordPressSpec {
                    tenant_id: "tenant-a".to_string(),
                    instance_id: inst_id,
                    target_version: "6.7.1".to_string(),
                    target_image: "php:8.2-fpm-alpine".to_string(),
                    restore_point_id: rp_id,
                    request_id: Uuid::new_v4(),
                    job_id: job_2,
                },
                "2026-12-05T10:01:00Z",
            )
            .unwrap();

        let rolled = store
            .complete_wordpress_job(
                job_2,
                false,
                Some("6.7.1"),
                None,
                Some(rp_id),
                None,
                true,
                Some("health check failed; rolled back to 6.6.2"),
                "2026-12-05T10:01:30Z",
            )
            .unwrap()
            .unwrap();
        assert_eq!(rolled.state, WordPressState::Active);
        assert_eq!(rolled.runtime_version, "6.6.2");
        assert_eq!(rolled.last_restore_point_id, Some(rp_id));
    }
}
