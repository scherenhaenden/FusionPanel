// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2024 FusionPanel

#![forbid(unsafe_code)]

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use thiserror::Error;
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DurableNodeIdentity {
    pub node_id: Uuid,
    pub fingerprint: String,
    pub management_scope: String,
    pub epoch: u64,
    pub enrolled_at: DateTime<Utc>,
    pub last_seen_at: DateTime<Utc>,
    pub revoked: bool,
}

#[derive(Debug, Error)]
pub enum IdentityError {
    #[error("Node {0} is revoked")]
    NodeRevoked(Uuid),
    #[error("Node {0} identity fingerprint mismatch")]
    FingerprintMismatch(Uuid),
    #[error("Node {0} not found")]
    NotFound(Uuid),
    #[error("Invalid identity field: {0}")]
    InvalidInput(String),
    #[error("Persistence error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Serialization error: {0}")]
    Serde(#[from] serde_json::Error),
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct NodeIdentityRegistry {
    nodes: HashMap<Uuid, DurableNodeIdentity>,
}

impl NodeIdentityRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn load_from_path(path: &Path) -> Result<Self, IdentityError> {
        if !path.exists() {
            return Ok(Self::new());
        }
        let raw = fs::read_to_string(path)?;
        let registry: Self = serde_json::from_str(&raw)?;
        Ok(registry)
    }

    pub fn save_to_path(&self, path: &Path) -> Result<(), IdentityError> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let tmp_path = path.with_extension("tmp");
        let payload = serde_json::to_string_pretty(self)?;
        fs::write(&tmp_path, payload)?;
        fs::rename(&tmp_path, path)?;
        Ok(())
    }

    /// Enroll a new node or verify & bump epoch for a reconnecting durable identity.
    pub fn enroll_or_reconnect(
        &mut self,
        node_id: Uuid,
        fingerprint: &str,
        management_scope: &str,
        now: DateTime<Utc>,
    ) -> Result<DurableNodeIdentity, IdentityError> {
        if fingerprint.trim().is_empty() {
            return Err(IdentityError::InvalidInput(
                "fingerprint cannot be empty".to_string(),
            ));
        }
        if management_scope.trim().is_empty() {
            return Err(IdentityError::InvalidInput(
                "management_scope cannot be empty".to_string(),
            ));
        }

        if let Some(existing) = self.nodes.get_mut(&node_id) {
            if existing.revoked {
                return Err(IdentityError::NodeRevoked(node_id));
            }
            if existing.fingerprint != fingerprint {
                return Err(IdentityError::FingerprintMismatch(node_id));
            }
            existing.epoch += 1;
            existing.last_seen_at = now;
            return Ok(existing.clone());
        }

        let identity = DurableNodeIdentity {
            node_id,
            fingerprint: fingerprint.to_string(),
            management_scope: management_scope.to_string(),
            epoch: 1,
            enrolled_at: now,
            last_seen_at: now,
            revoked: false,
        };
        self.nodes.insert(node_id, identity.clone());
        Ok(identity)
    }

    pub fn revoke(&mut self, node_id: Uuid) -> Result<(), IdentityError> {
        let identity = self
            .nodes
            .get_mut(&node_id)
            .ok_or(IdentityError::NotFound(node_id))?;
        identity.revoked = true;
        Ok(())
    }

    pub fn get(&self, node_id: Uuid) -> Option<&DurableNodeIdentity> {
        self.nodes.get(&node_id)
    }
}
