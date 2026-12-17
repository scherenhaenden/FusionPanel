#![forbid(unsafe_code)]

use crate::{ControlStore, StoreError};
use rusqlite::{params, OptionalExtension, TransactionBehavior};
use uuid::Uuid;

#[derive(Debug)]
pub struct ComposeReservation {
    pub request_id: Uuid,
}

impl ControlStore {
    fn ensure_compose_operations(&self) -> Result<(), StoreError> {
        self.conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS compose_runtime_operations (
                request_id TEXT PRIMARY KEY, tenant_id TEXT NOT NULL, stack_id TEXT NOT NULL,
                node_id TEXT NOT NULL, idempotency_key TEXT NOT NULL UNIQUE,
                action TEXT NOT NULL, status TEXT NOT NULL
             );
             CREATE UNIQUE INDEX IF NOT EXISTS compose_runtime_active
             ON compose_runtime_operations(stack_id) WHERE status = 'pending';",
        )?;
        Ok(())
    }

    pub fn reserve_compose_operation(
        &mut self,
        tenant: Uuid,
        stack: Uuid,
        node: Uuid,
        action: &str,
        key: &str,
    ) -> Result<ComposeReservation, StoreError> {
        if !matches!(action, "deploy" | "stop" | "remove" | "purge") {
            return Err(StoreError::Parse("Invalid Compose action".into()));
        }
        self.ensure_compose_operations()?;
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let existing: Option<(String, String, String, String, String)> = tx.query_row(
            "SELECT request_id, tenant_id, stack_id, node_id, action FROM compose_runtime_operations WHERE idempotency_key = ?1",
            [key], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        ).optional()?;
        if let Some((request, t, s, n, a)) = existing {
            if t != tenant.to_string()
                || s != stack.to_string()
                || n != node.to_string()
                || a != action
            {
                return Err(StoreError::IdempotencyConflict);
            }
            let request_id = Uuid::parse_str(&request)
                .map_err(|_| StoreError::Parse("Invalid Compose request ID".into()))?;
            tx.commit()?;
            return Ok(ComposeReservation { request_id });
        }
        let row: Option<(Option<String>, String)> = tx
            .query_row(
                "SELECT node_id, state FROM compose_stacks WHERE id = ?1 AND tenant_id = ?2",
                params![stack.to_string(), tenant.to_string()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let Some((assigned, state)) = row else {
            return Err(StoreError::ContainerNotFound(stack));
        };
        if assigned.as_deref() != Some(node.to_string().as_str()) {
            return Err(StoreError::ContainerConflict(
                "Compose node assignment mismatch".into(),
            ));
        }
        let pending: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM compose_runtime_operations WHERE stack_id = ?1 AND status = 'pending')",
            [stack.to_string()], |r| r.get(0),
        )?;
        if pending {
            return Err(StoreError::ContainerOperationInProgress);
        }
        let allowed = match action {
            "deploy" => matches!(
                state.as_str(),
                "created" | "stopped" | "running" | "removed" | "purged"
            ),
            "stop" => matches!(state.as_str(), "running" | "stopped"),
            "remove" => matches!(
                state.as_str(),
                "running" | "stopped" | "removed" | "reconciliation_required"
            ),
            "purge" => matches!(
                state.as_str(),
                "removed" | "purged" | "reconciliation_required"
            ),
            _ => false,
        };
        if !allowed {
            return Err(StoreError::ContainerConflict(
                "Invalid Compose state transition".into(),
            ));
        }
        let request_id = Uuid::new_v4();
        tx.execute(
            "INSERT INTO compose_runtime_operations VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'pending')",
            params![
                request_id.to_string(),
                tenant.to_string(),
                stack.to_string(),
                node.to_string(),
                key,
                action
            ],
        )?;
        tx.commit()?;
        Ok(ComposeReservation { request_id })
    }

    pub fn complete_compose_operation(
        &mut self,
        request: Uuid,
        node: Option<Uuid>,
        succeeded: bool,
        now: &str,
    ) -> Result<(), StoreError> {
        self.ensure_compose_operations()?;
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let row: Option<(String, String, String, String, String)> = tx.query_row(
            "SELECT tenant_id, stack_id, node_id, action, status FROM compose_runtime_operations WHERE request_id = ?1",
            [request.to_string()], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        ).optional()?;
        let Some((tenant, stack, assigned, action, status)) = row else {
            return Ok(());
        };
        if node.map(|n| n.to_string()).as_deref() != Some(assigned.as_str()) {
            return Err(StoreError::ContainerConflict(
                "Compose worker node mismatch".into(),
            ));
        }
        if status != "pending" {
            return Ok(());
        }
        let state = if !succeeded {
            "reconciliation_required"
        } else {
            match action.as_str() {
                "deploy" => "running",
                "stop" => "stopped",
                "remove" => "removed",
                "purge" => "purged",
                _ => return Err(StoreError::Parse("Invalid Compose action".into())),
            }
        };
        tx.execute(
            "UPDATE compose_stacks SET state = ?1, last_error = ?2, updated_at = ?3 WHERE id = ?4 AND tenant_id = ?5",
            params![state, if succeeded { None } else { Some("Compose operation failed; reconcile on the assigned node") }, now, stack, tenant],
        )?;
        tx.execute(
            "UPDATE compose_runtime_operations SET status = ?1 WHERE request_id = ?2",
            params![
                if succeeded { "succeeded" } else { "failed" },
                request.to_string()
            ],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn compose_can_delete(&self, tenant: Uuid, stack: Uuid) -> Result<bool, StoreError> {
        self.ensure_compose_operations()?;
        let allowed: Option<bool> = self
            .conn
            .query_row(
                "SELECT state IN ('created', 'removed', 'purged') AND NOT EXISTS (
                 SELECT 1 FROM compose_runtime_operations WHERE stack_id = ?1 AND status = 'pending'
             ) FROM compose_stacks WHERE id = ?1 AND tenant_id = ?2",
                params![stack.to_string(), tenant.to_string()],
                |r| r.get(0),
            )
            .optional()?;
        allowed.ok_or(StoreError::ContainerNotFound(stack))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::CreateComposeStackSpec;

    #[test]
    fn reservations_are_scoped_fenced_and_idempotent() {
        let mut store = ControlStore::new_in_memory().unwrap();
        let tenant = Uuid::new_v4();
        let node = Uuid::new_v4();
        let stack = store
            .create_compose_stack(
                tenant,
                CreateComposeStackSpec {
                    name: "test".into(),
                    compose_yaml: "services:\n  app:\n    image: example:latest\n".into(),
                    node_id: Some(node),
                    allow_host_network: false,
                },
                "now",
            )
            .unwrap();
        assert!(store
            .reserve_compose_operation(Uuid::new_v4(), stack.id, node, "deploy", "other")
            .is_err());
        let first = store
            .reserve_compose_operation(tenant, stack.id, node, "deploy", "key")
            .unwrap();
        let replay = store
            .reserve_compose_operation(tenant, stack.id, node, "deploy", "key")
            .unwrap();
        assert_eq!(first.request_id, replay.request_id);
        assert!(store
            .reserve_compose_operation(tenant, stack.id, node, "stop", "key")
            .is_err());
        assert!(store
            .reserve_compose_operation(tenant, stack.id, node, "deploy", "other")
            .is_err());
        assert!(!store.compose_can_delete(tenant, stack.id).unwrap());
        assert!(store
            .complete_compose_operation(first.request_id, Some(Uuid::new_v4()), true, "now")
            .is_err());
        store
            .complete_compose_operation(first.request_id, Some(node), true, "now")
            .unwrap();
        assert_eq!(
            store
                .get_compose_stack_for_tenant(stack.id, tenant)
                .unwrap()
                .unwrap()
                .state,
            "running"
        );
        assert!(!store.compose_can_delete(tenant, stack.id).unwrap());
    }
}
