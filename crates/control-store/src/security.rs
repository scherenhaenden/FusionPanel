#![forbid(unsafe_code)]

use crate::{ControlStore, StoreError};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ApiTokenRecord {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub user_id: Uuid,
    pub name: String,
    pub scopes: Vec<String>,
    pub created_at: String,
    pub revoked_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AuditLogEntry {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub actor_id: String,
    pub action: String,
    pub resource_type: String,
    pub resource_id: String,
    pub outcome: String,
    pub detail: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct UserMfaRecord {
    pub user_id: Uuid,
    pub totp_secret: String,
    pub enabled: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SecurityRuleRecord {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub rule_type: String,
    pub target: String,
    pub action: String,
    pub description: String,
    pub created_at: String,
}

impl ControlStore {
    #[allow(clippy::too_many_arguments)]
    pub fn create_api_token(
        &mut self,
        token_id: Uuid,
        tenant_id: Uuid,
        user_id: Uuid,
        name: &str,
        token_hash: &str,
        scopes: &[String],
        now: &str,
    ) -> Result<ApiTokenRecord, StoreError> {
        let scopes_json = serde_json::to_string(scopes)?;
        self.conn.execute(
            "INSERT INTO api_tokens (token_id, tenant_id, user_id, name, token_hash, scopes_json, created_at, revoked_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, NULL)",
            params![
                token_id.to_string(),
                tenant_id.to_string(),
                user_id.to_string(),
                name,
                token_hash,
                scopes_json,
                now,
            ],
        )?;
        Ok(ApiTokenRecord {
            id: token_id,
            tenant_id,
            user_id,
            name: name.to_string(),
            scopes: scopes.to_vec(),
            created_at: now.to_string(),
            revoked_at: None,
        })
    }

    pub fn list_api_tokens(&mut self, tenant_id: Uuid) -> Result<Vec<ApiTokenRecord>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT token_id, tenant_id, user_id, name, scopes_json, created_at, revoked_at
             FROM api_tokens
             WHERE tenant_id = ?1
             ORDER BY created_at DESC, token_id DESC",
        )?;
        let rows = stmt.query_map([tenant_id.to_string()], row_to_api_token)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }

    pub fn revoke_api_token(
        &mut self,
        tenant_id: Uuid,
        token_id: Uuid,
        now: &str,
    ) -> Result<bool, StoreError> {
        let changed = self.conn.execute(
            "UPDATE api_tokens
             SET revoked_at = COALESCE(revoked_at, ?1)
             WHERE token_id = ?2 AND tenant_id = ?3",
            params![now, token_id.to_string(), tenant_id.to_string()],
        )?;
        Ok(changed > 0)
    }

    pub fn lookup_active_api_token_by_hash(
        &mut self,
        token_hash: &str,
    ) -> Result<Option<ApiTokenRecord>, StoreError> {
        self.conn
            .query_row(
                "SELECT token_id, tenant_id, user_id, name, scopes_json, created_at, revoked_at
                 FROM api_tokens
                 WHERE token_hash = ?1 AND revoked_at IS NULL",
                [token_hash],
                row_to_api_token,
            )
            .optional()
            .map_err(StoreError::from)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn record_audit_log(
        &mut self,
        tenant_id: Uuid,
        actor_id: &str,
        action: &str,
        resource_type: &str,
        resource_id: &str,
        outcome: &str,
        detail: Option<&str>,
        now: &str,
    ) -> Result<AuditLogEntry, StoreError> {
        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO audit_logs (id, tenant_id, actor_id, action, resource_type, resource_id, outcome, detail, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                id.to_string(),
                tenant_id.to_string(),
                actor_id,
                action,
                resource_type,
                resource_id,
                outcome,
                detail,
                now,
            ],
        )?;
        Ok(AuditLogEntry {
            id,
            tenant_id,
            actor_id: actor_id.to_string(),
            action: action.to_string(),
            resource_type: resource_type.to_string(),
            resource_id: resource_id.to_string(),
            outcome: outcome.to_string(),
            detail: detail.map(str::to_string),
            created_at: now.to_string(),
        })
    }

    pub fn list_audit_logs(
        &mut self,
        tenant_id: Uuid,
        limit: usize,
    ) -> Result<Vec<AuditLogEntry>, StoreError> {
        let clamped = limit.clamp(1, 500) as i64;
        let mut stmt = self.conn.prepare(
            "SELECT id, tenant_id, actor_id, action, resource_type, resource_id, outcome, detail, created_at
             FROM audit_logs
             WHERE tenant_id = ?1
             ORDER BY rowid DESC
             LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![tenant_id.to_string(), clamped], |row| {
            let id_str: String = row.get(0)?;
            let tenant_str: String = row.get(1)?;
            let id = Uuid::parse_str(&id_str).map_err(|err| {
                rusqlite::Error::FromSqlConversionFailure(
                    0,
                    rusqlite::types::Type::Text,
                    Box::new(err),
                )
            })?;
            let tenant_id = Uuid::parse_str(&tenant_str).map_err(|err| {
                rusqlite::Error::FromSqlConversionFailure(
                    1,
                    rusqlite::types::Type::Text,
                    Box::new(err),
                )
            })?;
            Ok(AuditLogEntry {
                id,
                tenant_id,
                actor_id: row.get(2)?,
                action: row.get(3)?,
                resource_type: row.get(4)?,
                resource_id: row.get(5)?,
                outcome: row.get(6)?,
                detail: row.get(7)?,
                created_at: row.get(8)?,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }

    pub fn get_user_mfa(&mut self, user_id: Uuid) -> Result<Option<UserMfaRecord>, StoreError> {
        self.conn
            .query_row(
                "SELECT user_id, totp_secret, enabled, created_at, updated_at
                 FROM user_mfa WHERE user_id = ?1",
                [user_id.to_string()],
                |row| {
                    let uid_str: String = row.get(0)?;
                    let uid = Uuid::parse_str(&uid_str).map_err(|err| {
                        rusqlite::Error::FromSqlConversionFailure(
                            0,
                            rusqlite::types::Type::Text,
                            Box::new(err),
                        )
                    })?;
                    let enabled: i64 = row.get(2)?;
                    Ok(UserMfaRecord {
                        user_id: uid,
                        totp_secret: row.get(1)?,
                        enabled: enabled != 0,
                        created_at: row.get(3)?,
                        updated_at: row.get(4)?,
                    })
                },
            )
            .optional()
            .map_err(StoreError::from)
    }

    pub fn upsert_user_mfa_secret(
        &mut self,
        user_id: Uuid,
        totp_secret: &str,
        now: &str,
    ) -> Result<UserMfaRecord, StoreError> {
        self.conn.execute(
            "INSERT INTO user_mfa (user_id, totp_secret, enabled, created_at, updated_at)
             VALUES (?1, ?2, 0, ?3, ?3)
             ON CONFLICT(user_id) DO UPDATE SET totp_secret = excluded.totp_secret, enabled = 0, updated_at = excluded.updated_at",
            params![user_id.to_string(), totp_secret, now],
        )?;
        Ok(UserMfaRecord {
            user_id,
            totp_secret: totp_secret.to_string(),
            enabled: false,
            created_at: now.to_string(),
            updated_at: now.to_string(),
        })
    }

    pub fn enable_user_mfa(&mut self, user_id: Uuid, now: &str) -> Result<bool, StoreError> {
        let changed = self.conn.execute(
            "UPDATE user_mfa SET enabled = 1, updated_at = ?1 WHERE user_id = ?2",
            params![now, user_id.to_string()],
        )?;
        Ok(changed > 0)
    }

    pub fn disable_user_mfa(&mut self, user_id: Uuid) -> Result<bool, StoreError> {
        let changed = self.conn.execute(
            "DELETE FROM user_mfa WHERE user_id = ?1",
            [user_id.to_string()],
        )?;
        Ok(changed > 0)
    }

    pub fn list_security_rules(
        &mut self,
        tenant_id: Uuid,
    ) -> Result<Vec<SecurityRuleRecord>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT rule_id, tenant_id, rule_type, target, action, description, created_at
             FROM security_rules WHERE tenant_id = ?1 ORDER BY created_at DESC, rule_id DESC",
        )?;
        let rows = stmt.query_map([tenant_id.to_string()], |row| {
            let id_str: String = row.get(0)?;
            let tenant_str: String = row.get(1)?;
            let id = Uuid::parse_str(&id_str).map_err(|err| {
                rusqlite::Error::FromSqlConversionFailure(
                    0,
                    rusqlite::types::Type::Text,
                    Box::new(err),
                )
            })?;
            let tenant_id = Uuid::parse_str(&tenant_str).map_err(|err| {
                rusqlite::Error::FromSqlConversionFailure(
                    1,
                    rusqlite::types::Type::Text,
                    Box::new(err),
                )
            })?;
            Ok(SecurityRuleRecord {
                id,
                tenant_id,
                rule_type: row.get(2)?,
                target: row.get(3)?,
                action: row.get(4)?,
                description: row.get(5)?,
                created_at: row.get(6)?,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }

    pub fn create_security_rule(
        &mut self,
        tenant_id: Uuid,
        rule_type: &str,
        target: &str,
        action: &str,
        description: &str,
        now: &str,
    ) -> Result<SecurityRuleRecord, StoreError> {
        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO security_rules (rule_id, tenant_id, rule_type, target, action, description, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                id.to_string(),
                tenant_id.to_string(),
                rule_type,
                target,
                action,
                description,
                now,
            ],
        )?;
        Ok(SecurityRuleRecord {
            id,
            tenant_id,
            rule_type: rule_type.to_string(),
            target: target.to_string(),
            action: action.to_string(),
            description: description.to_string(),
            created_at: now.to_string(),
        })
    }

    pub fn delete_security_rule(
        &mut self,
        tenant_id: Uuid,
        rule_id: Uuid,
    ) -> Result<bool, StoreError> {
        let changed = self.conn.execute(
            "DELETE FROM security_rules WHERE rule_id = ?1 AND tenant_id = ?2",
            params![rule_id.to_string(), tenant_id.to_string()],
        )?;
        Ok(changed > 0)
    }
}

fn row_to_api_token(row: &rusqlite::Row<'_>) -> Result<ApiTokenRecord, rusqlite::Error> {
    let id_str: String = row.get(0)?;
    let tenant_str: String = row.get(1)?;
    let user_str: String = row.get(2)?;
    let scopes_json: String = row.get(4)?;
    let id = Uuid::parse_str(&id_str).map_err(|err| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(err))
    })?;
    let tenant_id = Uuid::parse_str(&tenant_str).map_err(|err| {
        rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(err))
    })?;
    let user_id = Uuid::parse_str(&user_str).map_err(|err| {
        rusqlite::Error::FromSqlConversionFailure(2, rusqlite::types::Type::Text, Box::new(err))
    })?;
    let scopes: Vec<String> = serde_json::from_str(&scopes_json).map_err(|err| {
        rusqlite::Error::FromSqlConversionFailure(4, rusqlite::types::Type::Text, Box::new(err))
    })?;
    Ok(ApiTokenRecord {
        id,
        tenant_id,
        user_id,
        name: row.get(3)?,
        scopes,
        created_at: row.get(5)?,
        revoked_at: row.get(6)?,
    })
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebAuthnCredentialRecord {
    pub id: Uuid,
    pub user_id: Uuid,
    pub tenant_id: Uuid,
    pub credential_id: String,
    pub public_key: String,
    pub label: String,
    pub sign_count: u32,
    pub created_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OidcProviderRecord {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    pub issuer_url: String,
    pub client_id: String,
    pub default_role: String,
    pub created_at: String,
}

impl ControlStore {
    fn ensure_auth_ext_tables(&self) -> Result<(), StoreError> {
        self.conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS webauthn_credentials (
                id TEXT PRIMARY KEY,
                user_id TEXT NOT NULL,
                tenant_id TEXT NOT NULL,
                credential_id TEXT NOT NULL UNIQUE,
                public_key TEXT NOT NULL,
                label TEXT NOT NULL,
                sign_count INTEGER NOT NULL,
                created_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS webauthn_challenges (
                challenge TEXT PRIMARY KEY,
                user_id TEXT,
                tenant_id TEXT,
                kind TEXT NOT NULL,
                expires_at_unix INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS oidc_providers (
                id TEXT PRIMARY KEY,
                tenant_id TEXT NOT NULL,
                name TEXT NOT NULL,
                issuer_url TEXT NOT NULL,
                client_id TEXT NOT NULL,
                client_secret TEXT NOT NULL,
                default_role TEXT NOT NULL,
                created_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS oidc_auth_states (
                state TEXT PRIMARY KEY,
                provider_id TEXT NOT NULL,
                tenant_id TEXT NOT NULL,
                code_challenge TEXT NOT NULL,
                expires_at_unix INTEGER NOT NULL
            );",
        )?;
        Ok(())
    }

    pub fn save_webauthn_challenge(
        &self,
        challenge: &str,
        user_id: Option<Uuid>,
        tenant_id: Option<Uuid>,
        kind: &str,
        expires_at_unix: i64,
    ) -> Result<(), StoreError> {
        self.ensure_auth_ext_tables()?;
        self.conn.execute(
            "INSERT INTO webauthn_challenges (challenge, user_id, tenant_id, kind, expires_at_unix)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                challenge,
                user_id.map(|u| u.to_string()),
                tenant_id.map(|t| t.to_string()),
                kind,
                expires_at_unix
            ],
        )?;
        Ok(())
    }

    #[allow(clippy::type_complexity)]
    pub fn consume_webauthn_challenge(
        &self,
        challenge: &str,
        expected_kind: &str,
        now_unix: i64,
    ) -> Result<Option<(Option<Uuid>, Option<Uuid>)>, StoreError> {
        self.ensure_auth_ext_tables()?;
        let row: Option<(Option<String>, Option<String>, String, i64)> = self
            .conn
            .query_row(
                "SELECT user_id, tenant_id, kind, expires_at_unix FROM webauthn_challenges WHERE challenge = ?1",
                [challenge],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?;
        self.conn.execute(
            "DELETE FROM webauthn_challenges WHERE challenge = ?1",
            [challenge],
        )?;
        let Some((u, t, kind, exp)) = row else {
            return Ok(None);
        };
        if kind != expected_kind || exp < now_unix {
            return Ok(None);
        }
        let user_id = u
            .as_deref()
            .map(Uuid::parse_str)
            .transpose()
            .map_err(|e| StoreError::Parse(e.to_string()))?;
        let tenant_id = t
            .as_deref()
            .map(Uuid::parse_str)
            .transpose()
            .map_err(|e| StoreError::Parse(e.to_string()))?;
        Ok(Some((user_id, tenant_id)))
    }

    pub fn register_webauthn_credential(
        &self,
        record: &WebAuthnCredentialRecord,
    ) -> Result<(), StoreError> {
        self.ensure_auth_ext_tables()?;
        self.conn.execute(
            "INSERT INTO webauthn_credentials (id, user_id, tenant_id, credential_id, public_key, label, sign_count, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                record.id.to_string(),
                record.user_id.to_string(),
                record.tenant_id.to_string(),
                record.credential_id,
                record.public_key,
                record.label,
                record.sign_count as i64,
                record.created_at
            ],
        )?;
        Ok(())
    }

    pub fn list_webauthn_credentials(
        &self,
        user_id: Uuid,
        tenant_id: Uuid,
    ) -> Result<Vec<WebAuthnCredentialRecord>, StoreError> {
        self.ensure_auth_ext_tables()?;
        let mut stmt = self.conn.prepare(
            "SELECT id, user_id, tenant_id, credential_id, public_key, label, sign_count, created_at
             FROM webauthn_credentials WHERE user_id = ?1 AND tenant_id = ?2 ORDER BY created_at DESC",
        )?;
        let rows = stmt.query_map(params![user_id.to_string(), tenant_id.to_string()], |r| {
            let id_s: String = r.get(0)?;
            let u_s: String = r.get(1)?;
            let t_s: String = r.get(2)?;
            let sc: i64 = r.get(6)?;
            Ok(WebAuthnCredentialRecord {
                id: Uuid::parse_str(&id_s).unwrap_or_default(),
                user_id: Uuid::parse_str(&u_s).unwrap_or_default(),
                tenant_id: Uuid::parse_str(&t_s).unwrap_or_default(),
                credential_id: r.get(3)?,
                public_key: r.get(4)?,
                label: r.get(5)?,
                sign_count: sc.max(0) as u32,
                created_at: r.get(7)?,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }

    pub fn get_webauthn_credential_by_cred_id(
        &self,
        credential_id: &str,
    ) -> Result<Option<WebAuthnCredentialRecord>, StoreError> {
        self.ensure_auth_ext_tables()?;
        self.conn
            .query_row(
                "SELECT id, user_id, tenant_id, credential_id, public_key, label, sign_count, created_at
                 FROM webauthn_credentials WHERE credential_id = ?1",
                [credential_id],
                |r| {
                    let id_s: String = r.get(0)?;
                    let u_s: String = r.get(1)?;
                    let t_s: String = r.get(2)?;
                    let sc: i64 = r.get(6)?;
                    Ok(WebAuthnCredentialRecord {
                        id: Uuid::parse_str(&id_s).unwrap_or_default(),
                        user_id: Uuid::parse_str(&u_s).unwrap_or_default(),
                        tenant_id: Uuid::parse_str(&t_s).unwrap_or_default(),
                        credential_id: r.get(3)?,
                        public_key: r.get(4)?,
                        label: r.get(5)?,
                        sign_count: sc.max(0) as u32,
                        created_at: r.get(7)?,
                    })
                },
            )
            .optional()
            .map_err(StoreError::from)
    }

    pub fn advance_webauthn_sign_count(
        &self,
        credential_id: &str,
        new_count: u32,
    ) -> Result<bool, StoreError> {
        self.ensure_auth_ext_tables()?;
        let affected = self.conn.execute(
            "UPDATE webauthn_credentials SET sign_count = ?1 WHERE credential_id = ?2 AND sign_count < ?1",
            params![new_count as i64, credential_id],
        )?;
        Ok(affected == 1)
    }

    pub fn delete_webauthn_credential(
        &self,
        id: Uuid,
        user_id: Uuid,
        tenant_id: Uuid,
    ) -> Result<bool, StoreError> {
        self.ensure_auth_ext_tables()?;
        let affected = self.conn.execute(
            "DELETE FROM webauthn_credentials WHERE id = ?1 AND user_id = ?2 AND tenant_id = ?3",
            params![id.to_string(), user_id.to_string(), tenant_id.to_string()],
        )?;
        Ok(affected == 1)
    }

    pub fn create_oidc_provider(
        &self,
        record: &OidcProviderRecord,
        client_secret: &str,
    ) -> Result<(), StoreError> {
        self.ensure_auth_ext_tables()?;
        self.conn.execute(
            "INSERT INTO oidc_providers (id, tenant_id, name, issuer_url, client_id, client_secret, default_role, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                record.id.to_string(),
                record.tenant_id.to_string(),
                record.name,
                record.issuer_url,
                record.client_id,
                client_secret,
                record.default_role,
                record.created_at
            ],
        )?;
        Ok(())
    }

    pub fn list_oidc_providers(
        &self,
        tenant_id: Uuid,
    ) -> Result<Vec<OidcProviderRecord>, StoreError> {
        self.ensure_auth_ext_tables()?;
        let mut stmt = self.conn.prepare(
            "SELECT id, tenant_id, name, issuer_url, client_id, default_role, created_at
             FROM oidc_providers WHERE tenant_id = ?1 ORDER BY created_at DESC",
        )?;
        let rows = stmt.query_map([tenant_id.to_string()], |r| {
            let id_s: String = r.get(0)?;
            let t_s: String = r.get(1)?;
            Ok(OidcProviderRecord {
                id: Uuid::parse_str(&id_s).unwrap_or_default(),
                tenant_id: Uuid::parse_str(&t_s).unwrap_or_default(),
                name: r.get(2)?,
                issuer_url: r.get(3)?,
                client_id: r.get(4)?,
                default_role: r.get(5)?,
                created_at: r.get(6)?,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }

    pub fn get_oidc_provider(&self, id: Uuid) -> Result<Option<OidcProviderRecord>, StoreError> {
        self.ensure_auth_ext_tables()?;
        self.conn
            .query_row(
                "SELECT id, tenant_id, name, issuer_url, client_id, default_role, created_at
                 FROM oidc_providers WHERE id = ?1",
                [id.to_string()],
                |r| {
                    let id_s: String = r.get(0)?;
                    let t_s: String = r.get(1)?;
                    Ok(OidcProviderRecord {
                        id: Uuid::parse_str(&id_s).unwrap_or_default(),
                        tenant_id: Uuid::parse_str(&t_s).unwrap_or_default(),
                        name: r.get(2)?,
                        issuer_url: r.get(3)?,
                        client_id: r.get(4)?,
                        default_role: r.get(5)?,
                        created_at: r.get(6)?,
                    })
                },
            )
            .optional()
            .map_err(StoreError::from)
    }

    pub fn delete_oidc_provider(&self, id: Uuid, tenant_id: Uuid) -> Result<bool, StoreError> {
        self.ensure_auth_ext_tables()?;
        let affected = self.conn.execute(
            "DELETE FROM oidc_providers WHERE id = ?1 AND tenant_id = ?2",
            params![id.to_string(), tenant_id.to_string()],
        )?;
        Ok(affected == 1)
    }

    pub fn save_oidc_auth_state(
        &self,
        state: &str,
        provider_id: Uuid,
        tenant_id: Uuid,
        code_challenge: &str,
        expires_at_unix: i64,
    ) -> Result<(), StoreError> {
        self.ensure_auth_ext_tables()?;
        self.conn.execute(
            "INSERT INTO oidc_auth_states (state, provider_id, tenant_id, code_challenge, expires_at_unix)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                state,
                provider_id.to_string(),
                tenant_id.to_string(),
                code_challenge,
                expires_at_unix
            ],
        )?;
        Ok(())
    }

    pub fn consume_oidc_auth_state(
        &self,
        state: &str,
        now_unix: i64,
    ) -> Result<Option<(Uuid, Uuid, String)>, StoreError> {
        self.ensure_auth_ext_tables()?;
        let row: Option<(String, String, String, i64)> = self
            .conn
            .query_row(
                "SELECT provider_id, tenant_id, code_challenge, expires_at_unix FROM oidc_auth_states WHERE state = ?1",
                [state],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?;
        self.conn
            .execute("DELETE FROM oidc_auth_states WHERE state = ?1", [state])?;
        let Some((p_s, t_s, code_challenge, exp)) = row else {
            return Ok(None);
        };
        if exp < now_unix {
            return Ok(None);
        }
        let pid = Uuid::parse_str(&p_s).map_err(|e| StoreError::Parse(e.to_string()))?;
        let tid = Uuid::parse_str(&t_s).map_err(|e| StoreError::Parse(e.to_string()))?;
        Ok(Some((pid, tid, code_challenge)))
    }

    fn ensure_token_governance_tables(&self) -> Result<(), StoreError> {
        self.conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS api_token_governance (
                token_id TEXT PRIMARY KEY,
                allowed_cidrs_json TEXT NOT NULL,
                rate_limit_rpm INTEGER,
                expires_at TEXT
            );
            CREATE TABLE IF NOT EXISTS api_token_rate_buckets (
                token_id TEXT NOT NULL,
                minute_bucket INTEGER NOT NULL,
                count INTEGER NOT NULL,
                PRIMARY KEY (token_id, minute_bucket)
            );",
        )?;
        Ok(())
    }

    pub fn set_api_token_governance(
        &self,
        token_id: Uuid,
        allowed_cidrs: &[String],
        rate_limit_rpm: Option<u32>,
        expires_at: Option<&str>,
    ) -> Result<(), StoreError> {
        self.ensure_token_governance_tables()?;
        let cidrs_json =
            serde_json::to_string(allowed_cidrs).map_err(|e| StoreError::Parse(e.to_string()))?;
        self.conn.execute(
            "INSERT INTO api_token_governance (token_id, allowed_cidrs_json, rate_limit_rpm, expires_at)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(token_id) DO UPDATE SET
                allowed_cidrs_json = excluded.allowed_cidrs_json,
                rate_limit_rpm = excluded.rate_limit_rpm,
                expires_at = excluded.expires_at",
            params![
                token_id.to_string(),
                cidrs_json,
                rate_limit_rpm.map(|v| v as i64),
                expires_at
            ],
        )?;
        Ok(())
    }

    pub fn check_api_token_governance(
        &self,
        token_id: Uuid,
        client_ip: std::net::IpAddr,
        now_unix: i64,
        now_rfc3339: &str,
    ) -> Result<ApiTokenGovernanceVerdict, StoreError> {
        self.ensure_token_governance_tables()?;
        let row: Option<(String, Option<i64>, Option<String>)> = self
            .conn
            .query_row(
                "SELECT allowed_cidrs_json, rate_limit_rpm, expires_at FROM api_token_governance WHERE token_id = ?1",
                [token_id.to_string()],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        let Some((cidrs_json, rate_limit_rpm, expires_at)) = row else {
            return Ok(ApiTokenGovernanceVerdict::Allowed);
        };
        if let Some(exp) = expires_at {
            if exp.as_str() <= now_rfc3339 {
                return Ok(ApiTokenGovernanceVerdict::Expired);
            }
        }
        let cidrs: Vec<String> =
            serde_json::from_str(&cidrs_json).map_err(|e| StoreError::Parse(e.to_string()))?;
        if !cidrs.is_empty() && !cidrs.iter().any(|c| ip_matches_cidr(client_ip, c)) {
            return Ok(ApiTokenGovernanceVerdict::IpDenied);
        }
        if let Some(limit) = rate_limit_rpm {
            if limit > 0 {
                let bucket = now_unix.div_euclid(60);
                let current: Option<i64> = self
                    .conn
                    .query_row(
                        "SELECT count FROM api_token_rate_buckets WHERE token_id = ?1 AND minute_bucket = ?2",
                        params![token_id.to_string(), bucket],
                        |r| r.get(0),
                    )
                    .optional()?;
                let count = current.unwrap_or(0);
                if count >= limit {
                    return Ok(ApiTokenGovernanceVerdict::RateLimited);
                }
                self.conn.execute(
                    "INSERT INTO api_token_rate_buckets (token_id, minute_bucket, count)
                     VALUES (?1, ?2, 1)
                     ON CONFLICT(token_id, minute_bucket) DO UPDATE SET count = count + 1",
                    params![token_id.to_string(), bucket],
                )?;
            }
        }
        Ok(ApiTokenGovernanceVerdict::Allowed)
    }

    fn ensure_jail_tables(&self) -> Result<(), StoreError> {
        self.conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS security_jail_policies (
                tenant_id TEXT NOT NULL,
                jail_name TEXT NOT NULL,
                enabled INTEGER NOT NULL,
                max_retries INTEGER NOT NULL,
                ban_seconds INTEGER NOT NULL,
                allowlist_cidrs_json TEXT NOT NULL,
                updated_at TEXT NOT NULL,
                PRIMARY KEY (tenant_id, jail_name)
            );
            CREATE TABLE IF NOT EXISTS security_jail_bans (
                tenant_id TEXT NOT NULL,
                jail_name TEXT NOT NULL,
                ip TEXT NOT NULL,
                reason TEXT NOT NULL,
                banned_at TEXT NOT NULL,
                PRIMARY KEY (tenant_id, jail_name, ip)
            );",
        )?;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn upsert_jail_policy(
        &self,
        tenant_id: Uuid,
        jail_name: &str,
        enabled: bool,
        max_retries: u32,
        ban_seconds: u32,
        allowlist_cidrs: &[String],
        now: &str,
    ) -> Result<(), StoreError> {
        self.ensure_jail_tables()?;
        let cidrs_json =
            serde_json::to_string(allowlist_cidrs).map_err(|e| StoreError::Parse(e.to_string()))?;
        self.conn.execute(
            "INSERT INTO security_jail_policies (tenant_id, jail_name, enabled, max_retries, ban_seconds, allowlist_cidrs_json, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(tenant_id, jail_name) DO UPDATE SET
                enabled = excluded.enabled,
                max_retries = excluded.max_retries,
                ban_seconds = excluded.ban_seconds,
                allowlist_cidrs_json = excluded.allowlist_cidrs_json,
                updated_at = excluded.updated_at",
            params![
                tenant_id.to_string(),
                jail_name,
                enabled as i64,
                max_retries as i64,
                ban_seconds as i64,
                cidrs_json,
                now
            ],
        )?;
        Ok(())
    }

    pub fn list_jail_policies(
        &self,
        tenant_id: Uuid,
    ) -> Result<Vec<serde_json::Value>, StoreError> {
        self.ensure_jail_tables()?;
        let mut stmt = self.conn.prepare(
            "SELECT jail_name, enabled, max_retries, ban_seconds, allowlist_cidrs_json, updated_at
             FROM security_jail_policies WHERE tenant_id = ?1 ORDER BY jail_name",
        )?;
        let rows = stmt.query_map([tenant_id.to_string()], |r| {
            let jail_name: String = r.get(0)?;
            let enabled: i64 = r.get(1)?;
            let max_retries: i64 = r.get(2)?;
            let ban_seconds: i64 = r.get(3)?;
            let cidrs_json: String = r.get(4)?;
            let updated_at: String = r.get(5)?;
            let allowlist: Vec<String> = serde_json::from_str(&cidrs_json).unwrap_or_default();
            Ok(serde_json::json!({
                "jail_name": jail_name,
                "enabled": enabled != 0,
                "max_retries": max_retries,
                "ban_seconds": ban_seconds,
                "allowlist_cidrs": allowlist,
                "updated_at": updated_at,
            }))
        })?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }

    pub fn unban_jail_ip(
        &self,
        tenant_id: Uuid,
        jail_name: &str,
        ip: &str,
    ) -> Result<bool, StoreError> {
        self.ensure_jail_tables()?;
        let affected = self.conn.execute(
            "DELETE FROM security_jail_bans WHERE tenant_id = ?1 AND jail_name = ?2 AND ip = ?3",
            params![tenant_id.to_string(), jail_name, ip],
        )?;
        Ok(affected > 0)
    }

    fn ensure_ssh_sbom_tables(&self) -> Result<(), StoreError> {
        self.conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS ssh_hardening_revisions (
                id TEXT PRIMARY KEY,
                tenant_id TEXT NOT NULL,
                revision INTEGER NOT NULL,
                state TEXT NOT NULL,
                policy_json TEXT NOT NULL,
                sshd_config TEXT NOT NULL,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS container_sboms (
                image TEXT PRIMARY KEY,
                tenant_id TEXT NOT NULL,
                sbom_json TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS container_cve_waivers (
                id TEXT PRIMARY KEY,
                tenant_id TEXT NOT NULL,
                image TEXT NOT NULL,
                cve_id TEXT NOT NULL,
                reason TEXT NOT NULL,
                created_at TEXT NOT NULL,
                UNIQUE(tenant_id, image, cve_id)
            );",
        )?;
        Ok(())
    }

    pub fn create_ssh_hardening_revision(
        &self,
        tenant_id: Uuid,
        policy_json: &serde_json::Value,
        sshd_config: &str,
        now: &str,
    ) -> Result<serde_json::Value, StoreError> {
        self.ensure_ssh_sbom_tables()?;
        let next_rev: i64 = self
            .conn
            .query_row(
                "SELECT COALESCE(MAX(revision), 0) + 1 FROM ssh_hardening_revisions WHERE tenant_id = ?1",
                [tenant_id.to_string()],
                |r| r.get(0),
            )?;
        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO ssh_hardening_revisions (id, tenant_id, revision, state, policy_json, sshd_config, created_at, updated_at)
             VALUES (?1, ?2, ?3, 'pending_confirm', ?4, ?5, ?6, ?6)",
            params![
                id.to_string(),
                tenant_id.to_string(),
                next_rev,
                policy_json.to_string(),
                sshd_config,
                now
            ],
        )?;
        Ok(serde_json::json!({
            "id": id,
            "tenant_id": tenant_id,
            "revision": next_rev,
            "state": "pending_confirm",
            "policy": policy_json,
            "sshd_config": sshd_config,
            "created_at": now,
            "updated_at": now,
        }))
    }

    pub fn transition_ssh_hardening_revision(
        &self,
        id: Uuid,
        tenant_id: Uuid,
        next_state: &str,
        now: &str,
    ) -> Result<bool, StoreError> {
        self.ensure_ssh_sbom_tables()?;
        let affected = self.conn.execute(
            "UPDATE ssh_hardening_revisions SET state = ?1, updated_at = ?2 WHERE id = ?3 AND tenant_id = ?4",
            params![next_state, now, id.to_string(), tenant_id.to_string()],
        )?;
        Ok(affected == 1)
    }

    pub fn list_ssh_hardening_revisions(
        &self,
        tenant_id: Uuid,
    ) -> Result<Vec<serde_json::Value>, StoreError> {
        self.ensure_ssh_sbom_tables()?;
        let mut stmt = self.conn.prepare(
            "SELECT id, revision, state, policy_json, sshd_config, created_at, updated_at
             FROM ssh_hardening_revisions WHERE tenant_id = ?1 ORDER BY revision DESC LIMIT 20",
        )?;
        let rows = stmt.query_map([tenant_id.to_string()], |r| {
            let id: String = r.get(0)?;
            let rev: i64 = r.get(1)?;
            let state: String = r.get(2)?;
            let pol_raw: String = r.get(3)?;
            let cfg: String = r.get(4)?;
            let created_at: String = r.get(5)?;
            let updated_at: String = r.get(6)?;
            let policy: serde_json::Value =
                serde_json::from_str(&pol_raw).unwrap_or(serde_json::json!({}));
            Ok(serde_json::json!({
                "id": id,
                "revision": rev,
                "state": state,
                "policy": policy,
                "sshd_config": cfg,
                "created_at": created_at,
                "updated_at": updated_at,
            }))
        })?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }

    pub fn upsert_container_sbom(
        &self,
        tenant_id: Uuid,
        image: &str,
        sbom_json: &serde_json::Value,
        now: &str,
    ) -> Result<(), StoreError> {
        self.ensure_ssh_sbom_tables()?;
        self.conn.execute(
            "INSERT INTO container_sboms (image, tenant_id, sbom_json, updated_at)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(image) DO UPDATE SET sbom_json = excluded.sbom_json, updated_at = excluded.updated_at",
            params![image, tenant_id.to_string(), sbom_json.to_string(), now],
        )?;
        Ok(())
    }

    pub fn get_container_sbom(
        &self,
        tenant_id: Uuid,
        image: &str,
    ) -> Result<Option<serde_json::Value>, StoreError> {
        self.ensure_ssh_sbom_tables()?;
        let raw: Option<String> = self
            .conn
            .query_row(
                "SELECT sbom_json FROM container_sboms WHERE image = ?1 AND tenant_id = ?2",
                params![image, tenant_id.to_string()],
                |r| r.get(0),
            )
            .optional()?;
        raw.map(|s| serde_json::from_str(&s).map_err(|e| StoreError::Parse(e.to_string())))
            .transpose()
    }

    pub fn add_cve_waiver(
        &self,
        tenant_id: Uuid,
        image: &str,
        cve_id: &str,
        reason: &str,
        now: &str,
    ) -> Result<Uuid, StoreError> {
        self.ensure_ssh_sbom_tables()?;
        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO container_cve_waivers (id, tenant_id, image, cve_id, reason, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(tenant_id, image, cve_id) DO UPDATE SET reason = excluded.reason",
            params![
                id.to_string(),
                tenant_id.to_string(),
                image,
                cve_id,
                reason,
                now
            ],
        )?;
        Ok(id)
    }

    pub fn has_cve_waiver(
        &self,
        tenant_id: Uuid,
        image: &str,
        cve_id: &str,
    ) -> Result<bool, StoreError> {
        self.ensure_ssh_sbom_tables()?;
        let exists: Option<String> = self
            .conn
            .query_row(
                "SELECT id FROM container_cve_waivers WHERE tenant_id = ?1 AND image = ?2 AND cve_id = ?3",
                params![tenant_id.to_string(), image, cve_id],
                |r| r.get(0),
            )
            .optional()?;
        Ok(exists.is_some())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApiTokenGovernanceVerdict {
    Allowed,
    Expired,
    IpDenied,
    RateLimited,
}

pub fn valid_cidr(cidr: &str) -> bool {
    let Some((ip_str, prefix_str)) = cidr.trim().split_once('/') else {
        return false;
    };
    let Ok(ip) = ip_str.parse::<std::net::IpAddr>() else {
        return false;
    };
    let Ok(prefix) = prefix_str.parse::<u8>() else {
        return false;
    };
    match ip {
        std::net::IpAddr::V4(_) => prefix <= 32,
        std::net::IpAddr::V6(_) => prefix <= 128,
    }
}

pub fn ip_matches_cidr(ip: std::net::IpAddr, cidr: &str) -> bool {
    let Some((net_str, prefix_str)) = cidr.trim().split_once('/') else {
        return false;
    };
    let (Ok(net), Ok(prefix)) = (
        net_str.parse::<std::net::IpAddr>(),
        prefix_str.parse::<u8>(),
    ) else {
        return false;
    };
    match (ip, net) {
        (std::net::IpAddr::V4(a), std::net::IpAddr::V4(b)) if prefix <= 32 => {
            let mask = if prefix == 0 {
                0u32
            } else {
                u32::MAX << (32 - prefix)
            };
            (u32::from(a) & mask) == (u32::from(b) & mask)
        }
        (std::net::IpAddr::V6(a), std::net::IpAddr::V6(b)) if prefix <= 128 => {
            let mask = if prefix == 0 {
                0u128
            } else {
                u128::MAX << (128 - prefix)
            };
            (u128::from(a) & mask) == (u128::from(b) & mask)
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn api_tokens_audit_logs_mfa_and_security_rules_roundtrip() {
        let mut store = ControlStore::new_in_memory().expect("open store");
        let tenant_id = Uuid::new_v4();
        let user_id = Uuid::new_v4();
        let token_id = Uuid::new_v4();

        let created = store
            .create_api_token(
                token_id,
                tenant_id,
                user_id,
                "ci-deploy",
                "hash-123",
                &["sites:read".to_string()],
                "100",
            )
            .expect("create token");
        assert_eq!(created.name, "ci-deploy");
        assert!(store
            .lookup_active_api_token_by_hash("hash-123")
            .unwrap()
            .is_some());
        assert!(store.revoke_api_token(tenant_id, token_id, "101").unwrap());
        assert!(store
            .lookup_active_api_token_by_hash("hash-123")
            .unwrap()
            .is_none());

        store
            .record_audit_log(
                tenant_id,
                "admin",
                "token.create",
                "api_token",
                &token_id.to_string(),
                "success",
                Some("ci-deploy"),
                "102",
            )
            .unwrap();
        let logs = store.list_audit_logs(tenant_id, 10).unwrap();
        assert_eq!(logs.len(), 1);
        assert_eq!(logs[0].action, "token.create");

        store
            .upsert_user_mfa_secret(user_id, "JBSWY3DPEHPK3PXP", "103")
            .unwrap();
        assert!(!store.get_user_mfa(user_id).unwrap().unwrap().enabled);
        assert!(store.enable_user_mfa(user_id, "104").unwrap());
        assert!(store.get_user_mfa(user_id).unwrap().unwrap().enabled);
        assert!(store.disable_user_mfa(user_id).unwrap());
        assert!(store.get_user_mfa(user_id).unwrap().is_none());

        let rule = store
            .create_security_rule(
                tenant_id,
                "firewall",
                "192.0.2.10/32",
                "deny",
                "block scanner",
                "105",
            )
            .unwrap();
        assert_eq!(store.list_security_rules(tenant_id).unwrap().len(), 1);
        assert!(store.delete_security_rule(tenant_id, rule.id).unwrap());
    }

    #[test]
    fn policy_revisions_enforce_expected_revision_and_secret_rotations_never_store_secrets() {
        let mut store = ControlStore::new_in_memory().unwrap();
        let tenant_id = Uuid::new_v4();
        let node_id = Uuid::new_v4();

        let rev1 = store
            .create_security_policy_revision(
                tenant_id,
                node_id,
                0,
                serde_json::json!([{"port": 443, "protocol": "tcp", "source_cidr": "0.0.0.0/0", "action": "allow"}]),
                "pending_confirm",
                Some("2026-12-05T22:01:00Z"),
                "2026-12-05T22:00:00Z",
            )
            .unwrap();
        assert_eq!(rev1.revision_number, 1);

        // Stale expected_revision = 0 must conflict
        let conflict = store.create_security_policy_revision(
            tenant_id,
            node_id,
            0,
            serde_json::json!([]),
            "pending_confirm",
            None,
            "2026-12-05T22:00:05Z",
        );
        assert!(matches!(
            conflict,
            Err(StoreError::Conflict {
                expected: 0,
                actual: 1
            })
        ));

        // Confirm rev1 -> confirmed
        let confirmed = store
            .transition_security_policy_revision(
                rev1.revision_id,
                tenant_id,
                "confirmed",
                None,
                "2026-12-05T22:00:10Z",
            )
            .unwrap()
            .unwrap();
        assert_eq!(confirmed.state, "confirmed");

        // Record secret rotation without raw secret
        let rot = store
            .create_secret_rotation(
                tenant_id,
                node_id,
                "service_token",
                "node-webhook",
                Uuid::new_v4(),
                "2026-12-05T22:00:20Z",
            )
            .unwrap();
        assert_eq!(rot.state, "rotating");
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SecurityPolicyRevisionRecord {
    pub revision_id: Uuid,
    pub tenant_id: Uuid,
    pub node_id: Uuid,
    pub revision_number: u64,
    pub rules: serde_json::Value,
    pub state: String,
    pub confirm_deadline: Option<String>,
    pub last_error: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SecretRotationRecord {
    pub rotation_id: Uuid,
    pub tenant_id: Uuid,
    pub node_id: Uuid,
    pub secret_scope: String,
    pub target_name: String,
    pub recovery_point_id: Uuid,
    pub state: String,
    pub last_error: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

impl ControlStore {
    pub fn list_security_policy_revisions(
        &self,
        tenant_id: Uuid,
    ) -> Result<Vec<SecurityPolicyRevisionRecord>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT revision_id, tenant_id, node_id, revision_number, rules_json, state, confirm_deadline, last_error, created_at, updated_at
             FROM security_policy_revisions
             WHERE tenant_id = ?1
             ORDER BY revision_number DESC, created_at DESC LIMIT 50",
        )?;
        let rows = stmt.query_map([tenant_id.to_string()], |row| {
            let rev_raw: String = row.get(0)?;
            let ten_raw: String = row.get(1)?;
            let node_raw: String = row.get(2)?;
            let rev_num: i64 = row.get(3)?;
            let rules_raw: String = row.get(4)?;
            Ok(SecurityPolicyRevisionRecord {
                revision_id: Uuid::parse_str(&rev_raw).unwrap_or_else(|_| Uuid::nil()),
                tenant_id: Uuid::parse_str(&ten_raw).unwrap_or_else(|_| Uuid::nil()),
                node_id: Uuid::parse_str(&node_raw).unwrap_or_else(|_| Uuid::nil()),
                revision_number: u64::try_from(rev_num).unwrap_or(0),
                rules: serde_json::from_str(&rules_raw).unwrap_or(serde_json::Value::Null),
                state: row.get(5)?,
                confirm_deadline: row.get(6)?,
                last_error: row.get(7)?,
                created_at: row.get(8)?,
                updated_at: row.get(9)?,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn create_security_policy_revision(
        &mut self,
        tenant_id: Uuid,
        node_id: Uuid,
        expected_revision: u64,
        rules: serde_json::Value,
        state: &str,
        confirm_deadline: Option<&str>,
        now: &str,
    ) -> Result<SecurityPolicyRevisionRecord, StoreError> {
        let tx = self.conn.transaction()?;
        let current_rev_i64: i64 = tx.query_row(
            "SELECT COALESCE(MAX(revision_number), 0) FROM security_policy_revisions WHERE tenant_id = ?1 AND node_id = ?2",
            params![tenant_id.to_string(), node_id.to_string()],
            |row| row.get(0),
        )?;
        let current_rev = u64::try_from(current_rev_i64).unwrap_or(0);
        if current_rev != expected_revision {
            return Err(StoreError::Conflict {
                expected: expected_revision,
                actual: current_rev,
            });
        }
        let next_rev = current_rev + 1;
        let revision_id = Uuid::new_v4();
        let rules_json = serde_json::to_string(&rules)?;
        tx.execute(
            "INSERT INTO security_policy_revisions (
                revision_id, tenant_id, node_id, revision_number, rules_json, state, confirm_deadline, last_error, created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, NULL, ?8, ?8)",
            params![
                revision_id.to_string(),
                tenant_id.to_string(),
                node_id.to_string(),
                i64::try_from(next_rev).unwrap_or(i64::MAX),
                rules_json,
                state,
                confirm_deadline,
                now,
            ],
        )?;
        tx.commit()?;
        Ok(SecurityPolicyRevisionRecord {
            revision_id,
            tenant_id,
            node_id,
            revision_number: next_rev,
            rules,
            state: state.to_string(),
            confirm_deadline: confirm_deadline.map(ToOwned::to_owned),
            last_error: None,
            created_at: now.to_string(),
            updated_at: now.to_string(),
        })
    }

    pub fn transition_security_policy_revision(
        &mut self,
        revision_id: Uuid,
        tenant_id: Uuid,
        new_state: &str,
        last_error: Option<&str>,
        now: &str,
    ) -> Result<Option<SecurityPolicyRevisionRecord>, StoreError> {
        let changed = self.conn.execute(
            "UPDATE security_policy_revisions
             SET state = ?1, last_error = ?2, updated_at = ?3
             WHERE revision_id = ?4 AND tenant_id = ?5",
            params![
                new_state,
                last_error,
                now,
                revision_id.to_string(),
                tenant_id.to_string(),
            ],
        )?;
        if changed == 0 {
            return Ok(None);
        }
        Ok(self
            .list_security_policy_revisions(tenant_id)?
            .into_iter()
            .find(|r| r.revision_id == revision_id))
    }

    pub fn list_secret_rotations(
        &self,
        tenant_id: Uuid,
    ) -> Result<Vec<SecretRotationRecord>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT rotation_id, tenant_id, node_id, secret_scope, target_name, recovery_point_id, state, last_error, created_at, updated_at
             FROM secret_rotations
             WHERE tenant_id = ?1
             ORDER BY created_at DESC LIMIT 50",
        )?;
        let rows = stmt.query_map([tenant_id.to_string()], |row| {
            let rot_raw: String = row.get(0)?;
            let ten_raw: String = row.get(1)?;
            let node_raw: String = row.get(2)?;
            let rp_raw: String = row.get(5)?;
            Ok(SecretRotationRecord {
                rotation_id: Uuid::parse_str(&rot_raw).unwrap_or_else(|_| Uuid::nil()),
                tenant_id: Uuid::parse_str(&ten_raw).unwrap_or_else(|_| Uuid::nil()),
                node_id: Uuid::parse_str(&node_raw).unwrap_or_else(|_| Uuid::nil()),
                secret_scope: row.get(3)?,
                target_name: row.get(4)?,
                recovery_point_id: Uuid::parse_str(&rp_raw).unwrap_or_else(|_| Uuid::nil()),
                state: row.get(6)?,
                last_error: row.get(7)?,
                created_at: row.get(8)?,
                updated_at: row.get(9)?,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }

    pub fn create_secret_rotation(
        &mut self,
        tenant_id: Uuid,
        node_id: Uuid,
        secret_scope: &str,
        target_name: &str,
        recovery_point_id: Uuid,
        now: &str,
    ) -> Result<SecretRotationRecord, StoreError> {
        let rotation_id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO secret_rotations (
                rotation_id, tenant_id, node_id, secret_scope, target_name, recovery_point_id, state, last_error, created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'rotating', NULL, ?7, ?7)",
            params![
                rotation_id.to_string(),
                tenant_id.to_string(),
                node_id.to_string(),
                secret_scope,
                target_name,
                recovery_point_id.to_string(),
                now,
            ],
        )?;
        Ok(SecretRotationRecord {
            rotation_id,
            tenant_id,
            node_id,
            secret_scope: secret_scope.to_string(),
            target_name: target_name.to_string(),
            recovery_point_id,
            state: "rotating".to_string(),
            last_error: None,
            created_at: now.to_string(),
            updated_at: now.to_string(),
        })
    }

    pub fn complete_secret_rotation(
        &mut self,
        rotation_id: Uuid,
        tenant_id: Uuid,
        new_state: &str,
        last_error: Option<&str>,
        now: &str,
    ) -> Result<Option<SecretRotationRecord>, StoreError> {
        let changed = self.conn.execute(
            "UPDATE secret_rotations
             SET state = ?1, last_error = ?2, updated_at = ?3
             WHERE rotation_id = ?4 AND tenant_id = ?5",
            params![
                new_state,
                last_error,
                now,
                rotation_id.to_string(),
                tenant_id.to_string(),
            ],
        )?;
        if changed == 0 {
            return Ok(None);
        }
        Ok(self
            .list_secret_rotations(tenant_id)?
            .into_iter()
            .find(|r| r.rotation_id == rotation_id))
    }
}
