use super::{ControlStore, StoreError};
use rusqlite::{params, TransactionBehavior};
use serde_json::Value;
use uuid::Uuid;

#[derive(Debug, Clone)]
pub struct PluginEvent {
    pub id: String,
    pub tenant_id: Uuid,
    pub hook: String,
    pub event: Value,
    pub occurred_at: String,
}
#[derive(Debug, Clone)]
pub struct PluginDelivery {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub plugin_id: Uuid,
    pub hook: String,
    pub event: Value,
    pub lease_token: String,
    pub attempts: u32,
}
impl ControlStore {
    pub fn enqueue_plugin_event(&mut self, event: &PluginEvent) -> Result<(), StoreError> {
        self.conn.execute(
            "INSERT OR IGNORE INTO plugin_events(id,tenant_id,hook,event_json,occurred_at) VALUES (?1,?2,?3,?4,?5)",
            params![event.id,event.tenant_id.to_string(),event.hook,serde_json::to_string(&event.event)?,event.occurred_at],
        )?;
        Ok(())
    }
    pub fn pending_plugin_events(&self) -> Result<Vec<PluginEvent>, StoreError> {
        let mut stmt = self.conn.prepare("SELECT id,tenant_id,hook,event_json,occurred_at FROM plugin_events WHERE expanded=0 ORDER BY rowid LIMIT 100")?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
            ))
        })?;
        let mut result = Vec::new();
        for row in rows {
            let (id, tenant, hook, event, occurred_at) = row?;
            result.push(PluginEvent {
                id,
                tenant_id: Uuid::parse_str(&tenant)
                    .map_err(|e| StoreError::Parse(e.to_string()))?,
                hook,
                event: serde_json::from_str(&event)?,
                occurred_at,
            });
        }
        Ok(result)
    }
    pub fn expand_plugin_event(
        &mut self,
        event: &PluginEvent,
        deliveries: &[(Uuid, Uuid)],
    ) -> Result<(), StoreError> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        for (id, plugin_id) in deliveries {
            tx.execute("INSERT OR IGNORE INTO plugin_deliveries(id,tenant_id,plugin_id,hook,event_json) VALUES (?1,?2,?3,?4,?5)",
                params![id.to_string(),event.tenant_id.to_string(),plugin_id.to_string(),event.hook,serde_json::to_string(&event.event)?])?;
        }
        tx.execute(
            "UPDATE plugin_events SET expanded=1 WHERE id=?1",
            params![event.id],
        )?;
        tx.commit()?;
        Ok(())
    }
    pub fn claim_plugin_delivery(
        &mut self,
        now: i64,
    ) -> Result<Option<PluginDelivery>, StoreError> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        // A worker may crash during its final attempt. Expire that lease
        // permanently so it cannot remain pending forever.
        tx.execute("UPDATE plugin_deliveries SET status='failed',lease_token=NULL WHERE status='pending' AND attempts>=5 AND lease_until<=?1",params![now])?;
        let row: Option<(String, String, String, String, String, u32)> = {
            use rusqlite::OptionalExtension;
            tx.query_row("SELECT id,tenant_id,plugin_id,hook,event_json,attempts FROM plugin_deliveries WHERE status='pending' AND next_at<=?1 AND lease_until<=?1 AND attempts<5 ORDER BY next_at,rowid LIMIT 1",params![now], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?))).optional()?
        };
        let Some((id, tenant, plugin, hook, event, attempts)) = row else {
            tx.commit()?;
            return Ok(None);
        };
        let token = Uuid::new_v4().to_string();
        tx.execute("UPDATE plugin_deliveries SET attempts=attempts+1,lease_until=?2,lease_token=?3 WHERE id=?1",params![id,now.saturating_add(60),token])?;
        tx.commit()?;
        let parse = |s: &str| Uuid::parse_str(s).map_err(|e| StoreError::Parse(e.to_string()));
        Ok(Some(PluginDelivery {
            id: parse(&id)?,
            tenant_id: parse(&tenant)?,
            plugin_id: parse(&plugin)?,
            hook,
            event: serde_json::from_str(&event)?,
            lease_token: token,
            attempts: attempts + 1,
        }))
    }
    pub fn finish_plugin_delivery(
        &mut self,
        delivery: &PluginDelivery,
        success: bool,
        now: i64,
    ) -> Result<(), StoreError> {
        let status = if success {
            "completed"
        } else if delivery.attempts >= 5 {
            "failed"
        } else {
            "pending"
        };
        let delay = 1_i64 << delivery.attempts.min(8);
        self.conn.execute("UPDATE plugin_deliveries SET status=?3,next_at=?4,lease_until=0,lease_token=NULL WHERE id=?1 AND lease_token=?2",
            params![delivery.id.to_string(),delivery.lease_token,status,now.saturating_add(delay)])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn event_expansion_and_leased_retries_are_idempotent() {
        let mut store = ControlStore::new_in_memory().unwrap();
        let event = PluginEvent {
            id: "job:test".into(),
            tenant_id: Uuid::new_v4(),
            hook: "on_site_create".into(),
            event: serde_json::json!({"site":"test"}),
            occurred_at: "2026-01-01T00:00:00Z".into(),
        };
        let delivery = Uuid::new_v4();
        let plugin = Uuid::new_v4();
        store.enqueue_plugin_event(&event).unwrap();
        store.enqueue_plugin_event(&event).unwrap();
        assert_eq!(store.pending_plugin_events().unwrap().len(), 1);
        store
            .expand_plugin_event(&event, &[(delivery, plugin)])
            .unwrap();
        store
            .expand_plugin_event(&event, &[(delivery, plugin)])
            .unwrap();
        let first = store.claim_plugin_delivery(100).unwrap().unwrap();
        assert_eq!(first.id, delivery);
        assert!(store.claim_plugin_delivery(101).unwrap().is_none());
        let next = store.claim_plugin_delivery(161).unwrap().unwrap();
        store.finish_plugin_delivery(&first, true, 161).unwrap();
        store.finish_plugin_delivery(&next, false, 161).unwrap();
        assert!(store.claim_plugin_delivery(162).unwrap().is_none());
        assert_eq!(
            store.claim_plugin_delivery(170).unwrap().unwrap().id,
            delivery
        );
    }
}
