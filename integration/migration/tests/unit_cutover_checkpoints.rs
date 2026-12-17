// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2024 FusionPanel

#![forbid(unsafe_code)]

use integration_migration::cutover::{CutoverCheckpoint, CutoverCoordinator, CutoverError};

#[test]
fn test_cutover_requires_explicit_approval_and_ordered_checkpoints() {
    let mut coord = CutoverCoordinator::new();
    coord
        .record_checkpoint(CutoverCheckpoint::PreflightVerified)
        .unwrap();
    coord
        .record_checkpoint(CutoverCheckpoint::TargetStaged)
        .unwrap();
    coord
        .record_checkpoint(CutoverCheckpoint::WriteFreezeEnabled)
        .unwrap();
    coord
        .record_checkpoint(CutoverCheckpoint::DigestVerified)
        .unwrap();

    // Without explicit approval, traffic switch must be blocked
    assert_eq!(
        coord.record_checkpoint(CutoverCheckpoint::TrafficSwitched),
        Err(CutoverError::ApprovalRequired)
    );

    coord.approve_cutover();
    coord
        .record_checkpoint(CutoverCheckpoint::TrafficSwitched)
        .unwrap();
    assert_eq!(coord.checkpoints().len(), 5);
}

#[test]
fn test_cutover_rollback_records_checkpoint_and_prevents_further_promotion() {
    let mut coord = CutoverCoordinator::new();
    coord
        .record_checkpoint(CutoverCheckpoint::PreflightVerified)
        .unwrap();
    coord.rollback("Digest mismatch during rehearsal").unwrap();
    assert!(coord.is_rolled_back());
    assert_eq!(
        coord.record_checkpoint(CutoverCheckpoint::TargetStaged),
        Err(CutoverError::AlreadyRolledBack)
    );
}
