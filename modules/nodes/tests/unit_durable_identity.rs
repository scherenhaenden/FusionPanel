// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2024 FusionPanel

#![forbid(unsafe_code)]

use chrono::Utc;
use nodes::durable_identity::{IdentityError, NodeIdentityRegistry};
use std::env;
use std::fs;
use uuid::Uuid;

#[test]
fn test_durable_identity_persists_across_restart_and_reconnect() {
    let dir = env::temp_dir().join(format!("fp_nodes_id_{}", Uuid::new_v4()));
    let path = dir.join("identities.json");
    let node_id = Uuid::new_v4();
    let now = Utc::now();

    let mut reg = NodeIdentityRegistry::new();
    let id1 = reg
        .enroll_or_reconnect(node_id, "sha256:abc123", "tenant-1", now)
        .unwrap();
    assert_eq!(id1.epoch, 1);
    reg.save_to_path(&path).unwrap();

    // Simulate restart by loading from disk
    let mut reloaded = NodeIdentityRegistry::load_from_path(&path).unwrap();
    let id2 = reloaded
        .enroll_or_reconnect(node_id, "sha256:abc123", "tenant-1", now)
        .unwrap();
    assert_eq!(id2.epoch, 2);

    // Wrong fingerprint is rejected
    assert!(matches!(
        reloaded.enroll_or_reconnect(node_id, "sha256:evil", "tenant-1", now),
        Err(IdentityError::FingerprintMismatch(_))
    ));

    // Revoked node is refused on reconnect
    reloaded.revoke(node_id).unwrap();
    assert!(matches!(
        reloaded.enroll_or_reconnect(node_id, "sha256:abc123", "tenant-1", now),
        Err(IdentityError::NodeRevoked(_))
    ));

    let _ = fs::remove_dir_all(&dir);
}
