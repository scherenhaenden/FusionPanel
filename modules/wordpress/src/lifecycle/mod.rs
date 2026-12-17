// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2024 FusionPanel

use serde::{Deserialize, Serialize};
use std::path::Path;
use thiserror::Error;

pub const DEFAULT_PINNED_WP_VERSION: &str = "6.4.3";
pub const DEFAULT_PINNED_PHP_VERSION: &str = "8.2";
pub const DEFAULT_PINNED_MARIADB_VERSION: &str = "10.11";
pub const SUPPORTED_UPGRADE_TARGET_WP_VERSION: &str = "6.5.5";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PinnedRuntime {
    pub wordpress_version: String,
    pub php_version: String,
    pub mariadb_version: String,
}

impl PinnedRuntime {
    pub fn default_supported() -> Self {
        Self {
            wordpress_version: DEFAULT_PINNED_WP_VERSION.to_string(),
            php_version: DEFAULT_PINNED_PHP_VERSION.to_string(),
            mariadb_version: DEFAULT_PINNED_MARIADB_VERSION.to_string(),
        }
    }

    pub fn validate(&self) -> Result<(), LifecycleError> {
        validate_pinned_version("wordpress", &self.wordpress_version)?;
        validate_pinned_version("php", &self.php_version)?;
        validate_pinned_version("mariadb", &self.mariadb_version)?;

        if !matches!(self.php_version.as_str(), "8.1" | "8.2" | "8.3") {
            return Err(LifecycleError::UnsupportedRuntime(format!(
                "Unsupported PHP runtime '{}'; supported: 8.1, 8.2, 8.3",
                self.php_version
            )));
        }

        if !matches!(self.mariadb_version.as_str(), "10.11" | "11.4") {
            return Err(LifecycleError::UnsupportedRuntime(format!(
                "Unsupported MariaDB runtime '{}'; supported: 10.11, 11.4",
                self.mariadb_version
            )));
        }

        Ok(())
    }
}

fn validate_pinned_version(component: &str, version: &str) -> Result<(), LifecycleError> {
    let trimmed = version.trim();
    if trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("latest")
        || trimmed.eq_ignore_ascii_case("stable")
        || trimmed.contains('*')
    {
        return Err(LifecycleError::UnpinnedRuntime(format!(
            "{component} version '{version}' is not pinned"
        )));
    }
    let parts: Vec<&str> = trimmed.split('.').collect();
    if parts.len() < 2
        || parts.len() > 3
        || parts
            .iter()
            .any(|p| p.is_empty() || !p.chars().all(|c| c.is_ascii_digit()))
    {
        return Err(LifecycleError::UnpinnedRuntime(format!(
            "{component} version '{version}' must be a numeric major.minor[.patch] version"
        )));
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SupportedUpgradePair {
    pub from_version: String,
    pub to_version: String,
}

pub fn supported_upgrade_pairs() -> Vec<SupportedUpgradePair> {
    vec![
        SupportedUpgradePair {
            from_version: "6.4.2".to_string(),
            to_version: "6.4.3".to_string(),
        },
        SupportedUpgradePair {
            from_version: DEFAULT_PINNED_WP_VERSION.to_string(),
            to_version: "6.5.0".to_string(),
        },
        SupportedUpgradePair {
            from_version: DEFAULT_PINNED_WP_VERSION.to_string(),
            to_version: SUPPORTED_UPGRADE_TARGET_WP_VERSION.to_string(),
        },
    ]
}

pub fn validate_upgrade_pair(from_version: &str, to_version: &str) -> Result<(), LifecycleError> {
    validate_pinned_version("wordpress", from_version)?;
    validate_pinned_version("wordpress", to_version)?;

    if from_version == to_version {
        return Err(LifecycleError::UnsupportedUpgradePair {
            from: from_version.to_string(),
            to: to_version.to_string(),
        });
    }

    let is_supported = supported_upgrade_pairs()
        .iter()
        .any(|p| p.from_version == from_version && p.to_version == to_version);

    if !is_supported {
        return Err(LifecycleError::UnsupportedUpgradePair {
            from: from_version.to_string(),
            to: to_version.to_string(),
        });
    }

    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HealthCheckInput {
    pub wp_config_present: bool,
    pub core_files_present: bool,
    pub db_reachable: bool,
    pub maintenance_mode: bool,
    pub http_status: Option<u16>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum HealthStatus {
    Healthy,
    Maintenance,
    Degraded { reason: String },
    Unhealthy { reason: String },
}

pub fn evaluate_health(input: &HealthCheckInput) -> HealthStatus {
    if !input.wp_config_present {
        return HealthStatus::Unhealthy {
            reason: "wp-config.php missing".to_string(),
        };
    }
    if !input.core_files_present {
        return HealthStatus::Unhealthy {
            reason: "WordPress core files missing".to_string(),
        };
    }
    if !input.db_reachable {
        return HealthStatus::Unhealthy {
            reason: "Database unreachable".to_string(),
        };
    }
    if input.maintenance_mode {
        return HealthStatus::Maintenance;
    }
    if let Some(code) = input.http_status {
        if code >= 500 {
            return HealthStatus::Unhealthy {
                reason: format!("HTTP upstream error ({code})"),
            };
        }
        if code >= 400 {
            return HealthStatus::Degraded {
                reason: format!("HTTP client/routing warning ({code})"),
            };
        }
    }
    HealthStatus::Healthy
}

pub fn probe_docroot_health(
    docroot: &Path,
    db_reachable: bool,
    http_status: Option<u16>,
) -> HealthStatus {
    let input = HealthCheckInput {
        wp_config_present: docroot.join("wp-config.php").is_file(),
        core_files_present: docroot.join("wp-includes").join("version.php").is_file(),
        db_reachable,
        maintenance_mode: docroot.join(".maintenance").exists(),
        http_status,
    };
    evaluate_health(&input)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LifecycleState {
    Provisioning,
    Running,
    Maintenance,
    Upgrading,
    Restoring,
    Degraded,
    Failed,
    Stopped,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LifecycleEvent {
    ProvisionSucceeded,
    ProvisionFailed,
    EnterMaintenance,
    ExitMaintenance,
    StartUpgrade,
    UpgradeSucceeded,
    UpgradeFailed,
    StartRestore,
    RestoreSucceeded,
    RestoreFailed,
    Stop,
    Start,
}

pub fn map_lifecycle_state(job_status: Option<&str>, health: &HealthStatus) -> LifecycleState {
    if let Some(status) = job_status {
        match status {
            "pending" | "provisioning" => return LifecycleState::Provisioning,
            "upgrading" => return LifecycleState::Upgrading,
            "restoring" => return LifecycleState::Restoring,
            "failed" => return LifecycleState::Failed,
            "stopped" => return LifecycleState::Stopped,
            _ => {}
        }
    }

    match health {
        HealthStatus::Healthy => LifecycleState::Running,
        HealthStatus::Maintenance => LifecycleState::Maintenance,
        HealthStatus::Degraded { .. } => LifecycleState::Degraded,
        HealthStatus::Unhealthy { .. } => LifecycleState::Failed,
    }
}

pub fn transition_state(
    current: LifecycleState,
    event: LifecycleEvent,
) -> Result<LifecycleState, LifecycleError> {
    use LifecycleEvent as E;
    use LifecycleState as S;

    let next = match (current, event) {
        (S::Provisioning, E::ProvisionSucceeded) => S::Running,
        (S::Provisioning, E::ProvisionFailed) => S::Failed,
        (S::Running, E::EnterMaintenance) => S::Maintenance,
        (S::Maintenance, E::ExitMaintenance) => S::Running,
        (S::Running | S::Maintenance, E::StartUpgrade) => S::Upgrading,
        (S::Upgrading, E::UpgradeSucceeded) => S::Running,
        (S::Upgrading, E::UpgradeFailed) => S::Degraded,
        (S::Running | S::Degraded | S::Failed | S::Maintenance, E::StartRestore) => S::Restoring,
        (S::Restoring, E::RestoreSucceeded) => S::Running,
        (S::Restoring, E::RestoreFailed) => S::Failed,
        (S::Running | S::Maintenance | S::Degraded, E::Stop) => S::Stopped,
        (S::Stopped, E::Start) => S::Running,
        _ => {
            return Err(LifecycleError::InvalidTransition {
                from: current,
                event: format!("{event:?}"),
            });
        }
    };

    Ok(next)
}

#[derive(Error, Debug, PartialEq, Eq)]
pub enum LifecycleError {
    #[error("Unpinned runtime: {0}")]
    UnpinnedRuntime(String),
    #[error("Unsupported runtime: {0}")]
    UnsupportedRuntime(String),
    #[error("Unsupported upgrade pair: {from} -> {to}")]
    UnsupportedUpgradePair { from: String, to: String },
    #[error("Invalid lifecycle transition from {from:?} on event {event}")]
    InvalidTransition { from: LifecycleState, event: String },
}
