// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2024 FusionPanel

#![forbid(unsafe_code)]

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CutoverCheckpoint {
    PreflightVerified,
    TargetStaged,
    WriteFreezeEnabled,
    DigestVerified,
    TrafficSwitched,
    RolledBack { reason: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CutoverError {
    ApprovalRequired,
    InvalidOrder(&'static str),
    AlreadyRolledBack,
}

#[derive(Debug, Default)]
pub struct CutoverCoordinator {
    checkpoints: Vec<CutoverCheckpoint>,
    approved: bool,
    rolled_back: bool,
}

impl CutoverCoordinator {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn approve_cutover(&mut self) {
        self.approved = true;
    }

    pub fn record_checkpoint(&mut self, checkpoint: CutoverCheckpoint) -> Result<(), CutoverError> {
        if self.rolled_back {
            return Err(CutoverError::AlreadyRolledBack);
        }

        match &checkpoint {
            CutoverCheckpoint::PreflightVerified => {}
            CutoverCheckpoint::TargetStaged => {
                if !self
                    .checkpoints
                    .contains(&CutoverCheckpoint::PreflightVerified)
                {
                    return Err(CutoverError::InvalidOrder(
                        "PreflightVerified must precede TargetStaged",
                    ));
                }
            }
            CutoverCheckpoint::WriteFreezeEnabled => {
                if !self.checkpoints.contains(&CutoverCheckpoint::TargetStaged) {
                    return Err(CutoverError::InvalidOrder(
                        "TargetStaged must precede WriteFreezeEnabled",
                    ));
                }
            }
            CutoverCheckpoint::DigestVerified => {
                if !self
                    .checkpoints
                    .contains(&CutoverCheckpoint::WriteFreezeEnabled)
                {
                    return Err(CutoverError::InvalidOrder(
                        "WriteFreezeEnabled must precede DigestVerified",
                    ));
                }
            }
            CutoverCheckpoint::TrafficSwitched => {
                if !self.approved {
                    return Err(CutoverError::ApprovalRequired);
                }
                if !self
                    .checkpoints
                    .contains(&CutoverCheckpoint::DigestVerified)
                {
                    return Err(CutoverError::InvalidOrder(
                        "DigestVerified must precede TrafficSwitched",
                    ));
                }
            }
            CutoverCheckpoint::RolledBack { .. } => {
                self.rolled_back = true;
            }
        }

        self.checkpoints.push(checkpoint);
        Ok(())
    }

    pub fn rollback(&mut self, reason: impl Into<String>) -> Result<(), CutoverError> {
        self.record_checkpoint(CutoverCheckpoint::RolledBack {
            reason: reason.into(),
        })
    }

    pub fn checkpoints(&self) -> &[CutoverCheckpoint] {
        &self.checkpoints
    }

    pub fn is_rolled_back(&self) -> bool {
        self.rolled_back
    }
}
