#![forbid(unsafe_code)]

use crate::{ControlStore, StoreError};
use rusqlite::{params, Row};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NewPortalMarketplaceItemSpec {
    pub tenant_id: Uuid,
    pub slug: String,
    pub title: String,
    pub category: String,
    pub version: String,
    pub manifest_url: String,
    pub published: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PortalMarketplaceItem {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub slug: String,
    pub title: String,
    pub category: String,
    pub version: String,
    pub manifest_url: String,
    pub published: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct UpsertPwaManifestSpec {
    pub tenant_id: Uuid,
    pub domain: String,
    pub app_name: String,
    pub short_name: String,
    pub theme_color: String,
    pub background_color: String,
    pub offline_cache_enabled: bool,
    pub service_worker_scope: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PwaManifestConfig {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub domain: String,
    pub app_name: String,
    pub short_name: String,
    pub theme_color: String,
    pub background_color: String,
    pub offline_cache_enabled: bool,
    pub service_worker_scope: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NewPushSubscriptionSpec {
    pub tenant_id: Uuid,
    pub user_id: Uuid,
    pub endpoint: String,
    pub p256dh_key: String,
    pub auth_secret: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PushNotificationSub {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub user_id: Uuid,
    pub endpoint: String,
    pub p256dh_key: String,
    pub auth_secret: String,
    pub active: bool,
    pub created_at: String,
}

fn row_to_portal_item(row: &Row<'_>) -> Result<PortalMarketplaceItem, rusqlite::Error> {
    let id_str: String = row.get(0)?;
    let tenant_str: String = row.get(1)?;
    let published_int: i64 = row.get(7)?;
    Ok(PortalMarketplaceItem {
        id: Uuid::parse_str(&id_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
        })?,
        tenant_id: Uuid::parse_str(&tenant_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(e))
        })?,
        slug: row.get(2)?,
        title: row.get(3)?,
        category: row.get(4)?,
        version: row.get(5)?,
        manifest_url: row.get(6)?,
        published: published_int != 0,
        created_at: row.get(8)?,
        updated_at: row.get(9)?,
    })
}

fn row_to_pwa_manifest(row: &Row<'_>) -> Result<PwaManifestConfig, rusqlite::Error> {
    let id_str: String = row.get(0)?;
    let tenant_str: String = row.get(1)?;
    let offline_int: i64 = row.get(7)?;
    Ok(PwaManifestConfig {
        id: Uuid::parse_str(&id_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
        })?,
        tenant_id: Uuid::parse_str(&tenant_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(e))
        })?,
        domain: row.get(2)?,
        app_name: row.get(3)?,
        short_name: row.get(4)?,
        theme_color: row.get(5)?,
        background_color: row.get(6)?,
        offline_cache_enabled: offline_int != 0,
        service_worker_scope: row.get(8)?,
        updated_at: row.get(9)?,
    })
}

fn row_to_push_sub(row: &Row<'_>) -> Result<PushNotificationSub, rusqlite::Error> {
    let id_str: String = row.get(0)?;
    let tenant_str: String = row.get(1)?;
    let user_str: String = row.get(2)?;
    let active_int: i64 = row.get(6)?;
    Ok(PushNotificationSub {
        id: Uuid::parse_str(&id_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
        })?,
        tenant_id: Uuid::parse_str(&tenant_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(e))
        })?,
        user_id: Uuid::parse_str(&user_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(2, rusqlite::types::Type::Text, Box::new(e))
        })?,
        endpoint: row.get(3)?,
        p256dh_key: row.get(4)?,
        auth_secret: row.get(5)?,
        active: active_int != 0,
        created_at: row.get(7)?,
    })
}

impl ControlStore {
    pub fn publish_portal_item(
        &self,
        spec: NewPortalMarketplaceItemSpec,
        now: &str,
    ) -> Result<PortalMarketplaceItem, StoreError> {
        let slug = spec.slug.trim().to_ascii_lowercase();
        if slug.is_empty()
            || spec.title.trim().is_empty()
            || spec.category.trim().is_empty()
            || spec.version.trim().is_empty()
            || spec.manifest_url.trim().is_empty()
        {
            return Err(StoreError::Parse(
                "invalid developer portal marketplace item specification".to_string(),
            ));
        }

        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO portal_marketplace_items (
                id, tenant_id, slug, title, category, version, manifest_url, published,
                created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9)",
            params![
                id.to_string(),
                spec.tenant_id.to_string(),
                slug,
                spec.title.trim(),
                spec.category.trim(),
                spec.version.trim(),
                spec.manifest_url.trim(),
                if spec.published { 1 } else { 0 },
                now,
            ],
        )?;

        self.conn
            .query_row(
                "SELECT id, tenant_id, slug, title, category, version, manifest_url, published,
                        created_at, updated_at
                 FROM portal_marketplace_items WHERE id = ?1",
                params![id.to_string()],
                row_to_portal_item,
            )
            .map_err(StoreError::from)
    }

    pub fn list_portal_items(
        &self,
        tenant_id: Uuid,
    ) -> Result<Vec<PortalMarketplaceItem>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, tenant_id, slug, title, category, version, manifest_url, published,
                    created_at, updated_at
             FROM portal_marketplace_items WHERE tenant_id = ?1 ORDER BY slug ASC",
        )?;
        let rows = stmt.query_map(params![tenant_id.to_string()], row_to_portal_item)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }

    pub fn upsert_pwa_manifest(
        &self,
        spec: UpsertPwaManifestSpec,
        now: &str,
    ) -> Result<PwaManifestConfig, StoreError> {
        let domain = spec.domain.trim().to_ascii_lowercase();
        if domain.is_empty()
            || spec.app_name.trim().is_empty()
            || spec.short_name.trim().is_empty()
            || spec.theme_color.trim().is_empty()
            || spec.background_color.trim().is_empty()
            || spec.service_worker_scope.trim().is_empty()
        {
            return Err(StoreError::Parse(
                "invalid PWA manifest configuration".to_string(),
            ));
        }

        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO pwa_manifests (
                id, tenant_id, domain, app_name, short_name, theme_color, background_color,
                offline_cache_enabled, service_worker_scope, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
             ON CONFLICT(tenant_id, domain) DO UPDATE SET
                app_name = excluded.app_name,
                short_name = excluded.short_name,
                theme_color = excluded.theme_color,
                background_color = excluded.background_color,
                offline_cache_enabled = excluded.offline_cache_enabled,
                service_worker_scope = excluded.service_worker_scope,
                updated_at = excluded.updated_at",
            params![
                id.to_string(),
                spec.tenant_id.to_string(),
                domain,
                spec.app_name.trim(),
                spec.short_name.trim(),
                spec.theme_color.trim(),
                spec.background_color.trim(),
                if spec.offline_cache_enabled { 1 } else { 0 },
                spec.service_worker_scope.trim(),
                now,
            ],
        )?;

        self.conn
            .query_row(
                "SELECT id, tenant_id, domain, app_name, short_name, theme_color, background_color,
                        offline_cache_enabled, service_worker_scope, updated_at
                 FROM pwa_manifests WHERE tenant_id = ?1 AND domain = ?2",
                params![spec.tenant_id.to_string(), domain],
                row_to_pwa_manifest,
            )
            .map_err(StoreError::from)
    }

    pub fn register_push_subscription(
        &self,
        spec: NewPushSubscriptionSpec,
        now: &str,
    ) -> Result<PushNotificationSub, StoreError> {
        let endpoint = spec.endpoint.trim();
        if endpoint.is_empty()
            || spec.p256dh_key.trim().is_empty()
            || spec.auth_secret.trim().is_empty()
        {
            return Err(StoreError::Parse(
                "invalid push notification subscription".to_string(),
            ));
        }

        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO push_subscriptions (
                id, tenant_id, user_id, endpoint, p256dh_key, auth_secret, active, created_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1, ?7)
             ON CONFLICT(tenant_id, endpoint) DO UPDATE SET
                user_id = excluded.user_id,
                p256dh_key = excluded.p256dh_key,
                auth_secret = excluded.auth_secret,
                active = 1",
            params![
                id.to_string(),
                spec.tenant_id.to_string(),
                spec.user_id.to_string(),
                endpoint,
                spec.p256dh_key.trim(),
                spec.auth_secret.trim(),
                now,
            ],
        )?;

        self.conn
            .query_row(
                "SELECT id, tenant_id, user_id, endpoint, p256dh_key, auth_secret, active, created_at
                 FROM push_subscriptions WHERE tenant_id = ?1 AND endpoint = ?2",
                params![spec.tenant_id.to_string(), endpoint],
                row_to_push_sub,
            )
            .map_err(StoreError::from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_publishing_and_tenant_isolation() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant_a = Uuid::new_v4();
        let tenant_b = Uuid::new_v4();

        let item = store
            .publish_portal_item(
                NewPortalMarketplaceItemSpec {
                    tenant_id: tenant_a,
                    slug: "Redis-Cache-Pack".to_string(),
                    title: "Redis Cache Pack".to_string(),
                    category: "plugin".to_string(),
                    version: "1.2.0".to_string(),
                    manifest_url: "https://marketplace.example.net/plugins/redis-cache.json"
                        .to_string(),
                    published: true,
                },
                "2026-12-17T17:00:00Z",
            )
            .unwrap();
        assert_eq!(item.slug, "redis-cache-pack");
        assert!(item.published);

        let items_a = store.list_portal_items(tenant_a).unwrap();
        assert_eq!(items_a.len(), 1);
        assert_eq!(items_a[0].id, item.id);

        let items_b = store.list_portal_items(tenant_b).unwrap();
        assert!(items_b.is_empty());
    }

    #[test]
    fn custom_domain_pwa_manifest_upsert_and_tenant_isolation() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant_a = Uuid::new_v4();
        let tenant_b = Uuid::new_v4();

        let initial = store
            .upsert_pwa_manifest(
                UpsertPwaManifestSpec {
                    tenant_id: tenant_a,
                    domain: "Portal.Example.NET".to_string(),
                    app_name: "FusionPortal".to_string(),
                    short_name: "Portal".to_string(),
                    theme_color: "#0f172a".to_string(),
                    background_color: "#ffffff".to_string(),
                    offline_cache_enabled: true,
                    service_worker_scope: "/".to_string(),
                },
                "2026-12-17T17:01:00Z",
            )
            .unwrap();
        assert_eq!(initial.domain, "portal.example.net");
        assert!(initial.offline_cache_enabled);

        let updated = store
            .upsert_pwa_manifest(
                UpsertPwaManifestSpec {
                    tenant_id: tenant_a,
                    domain: "portal.example.net".to_string(),
                    app_name: "FusionPortal Pro".to_string(),
                    short_name: "PortalPro".to_string(),
                    theme_color: "#1e293b".to_string(),
                    background_color: "#020617".to_string(),
                    offline_cache_enabled: false,
                    service_worker_scope: "/app".to_string(),
                },
                "2026-12-17T17:02:00Z",
            )
            .unwrap();
        assert_eq!(updated.id, initial.id);
        assert_eq!(updated.app_name, "FusionPortal Pro");
        assert!(!updated.offline_cache_enabled);

        let tenant_b_manifest = store
            .upsert_pwa_manifest(
                UpsertPwaManifestSpec {
                    tenant_id: tenant_b,
                    domain: "portal.example.net".to_string(),
                    app_name: "Tenant B Portal".to_string(),
                    short_name: "BPortal".to_string(),
                    theme_color: "#111827".to_string(),
                    background_color: "#f8fafc".to_string(),
                    offline_cache_enabled: true,
                    service_worker_scope: "/".to_string(),
                },
                "2026-12-17T17:03:00Z",
            )
            .unwrap();
        assert_ne!(tenant_b_manifest.id, initial.id);
        assert_eq!(tenant_b_manifest.tenant_id, tenant_b);
    }

    #[test]
    fn push_notification_subscription_registration_and_isolation() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant_a = Uuid::new_v4();
        let tenant_b = Uuid::new_v4();
        let user_a = Uuid::new_v4();
        let user_b = Uuid::new_v4();

        let sub_a = store
            .register_push_subscription(
                NewPushSubscriptionSpec {
                    tenant_id: tenant_a,
                    user_id: user_a,
                    endpoint: "https://push.example.net/sub/abc123".to_string(),
                    p256dh_key: "BOr...p256dh".to_string(),
                    auth_secret: "auth...secret".to_string(),
                },
                "2026-12-17T17:05:00Z",
            )
            .unwrap();
        assert!(sub_a.active);
        assert_eq!(sub_a.tenant_id, tenant_a);

        // Same endpoint in another tenant creates an isolated subscription record
        let sub_b = store
            .register_push_subscription(
                NewPushSubscriptionSpec {
                    tenant_id: tenant_b,
                    user_id: user_b,
                    endpoint: "https://push.example.net/sub/abc123".to_string(),
                    p256dh_key: "BOr...p256dh-b".to_string(),
                    auth_secret: "auth...secret-b".to_string(),
                },
                "2026-12-17T17:06:00Z",
            )
            .unwrap();
        assert_ne!(sub_b.id, sub_a.id);
        assert_eq!(sub_b.tenant_id, tenant_b);
    }
}
