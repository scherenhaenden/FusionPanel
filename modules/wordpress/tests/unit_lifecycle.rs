// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2024 FusionPanel

#![forbid(unsafe_code)]

use std::fs;
use tempfile::tempdir;
use wordpress::lifecycle::{
    evaluate_health, map_lifecycle_state, probe_docroot_health, transition_state,
    validate_upgrade_pair, HealthCheckInput, HealthStatus, LifecycleError, LifecycleEvent,
    LifecycleState, PinnedRuntime, DEFAULT_PINNED_WP_VERSION, SUPPORTED_UPGRADE_TARGET_WP_VERSION,
};

#[test]
fn test_pinned_runtime_validation() {
    let valid = PinnedRuntime::default_supported();
    assert!(valid.validate().is_ok());

    let unpinned_wp = PinnedRuntime {
        wordpress_version: "latest".to_string(),
        ..PinnedRuntime::default_supported()
    };
    assert!(matches!(
        unpinned_wp.validate(),
        Err(LifecycleError::UnpinnedRuntime(_))
    ));

    let wildcard_php = PinnedRuntime {
        php_version: "8.*".to_string(),
        ..PinnedRuntime::default_supported()
    };
    assert!(matches!(
        wildcard_php.validate(),
        Err(LifecycleError::UnpinnedRuntime(_))
    ));

    let unsupported_php = PinnedRuntime {
        php_version: "7.4".to_string(),
        ..PinnedRuntime::default_supported()
    };
    assert!(matches!(
        unsupported_php.validate(),
        Err(LifecycleError::UnsupportedRuntime(_))
    ));
}

#[test]
fn test_upgrade_pair_validation() {
    assert!(validate_upgrade_pair(
        DEFAULT_PINNED_WP_VERSION,
        SUPPORTED_UPGRADE_TARGET_WP_VERSION
    )
    .is_ok());

    assert!(matches!(
        validate_upgrade_pair(DEFAULT_PINNED_WP_VERSION, DEFAULT_PINNED_WP_VERSION),
        Err(LifecycleError::UnsupportedUpgradePair { .. })
    ));

    assert!(matches!(
        validate_upgrade_pair(DEFAULT_PINNED_WP_VERSION, "6.9.0"),
        Err(LifecycleError::UnsupportedUpgradePair { .. })
    ));

    assert!(matches!(
        validate_upgrade_pair(DEFAULT_PINNED_WP_VERSION, "latest"),
        Err(LifecycleError::UnpinnedRuntime(_))
    ));
}

#[test]
fn test_healthcheck_and_docroot_probe() {
    let healthy = HealthCheckInput {
        wp_config_present: true,
        core_files_present: true,
        db_reachable: true,
        maintenance_mode: false,
        http_status: Some(200),
    };
    assert_eq!(evaluate_health(&healthy), HealthStatus::Healthy);

    let maintenance = HealthCheckInput {
        maintenance_mode: true,
        ..healthy.clone()
    };
    assert_eq!(evaluate_health(&maintenance), HealthStatus::Maintenance);

    let degraded = HealthCheckInput {
        http_status: Some(404),
        ..healthy.clone()
    };
    assert!(matches!(
        evaluate_health(&degraded),
        HealthStatus::Degraded { .. }
    ));

    let db_down = HealthCheckInput {
        db_reachable: false,
        ..healthy
    };
    assert!(matches!(
        evaluate_health(&db_down),
        HealthStatus::Unhealthy { .. }
    ));

    let dir = tempdir().unwrap();
    assert!(matches!(
        probe_docroot_health(dir.path(), true, Some(200)),
        HealthStatus::Unhealthy { .. }
    ));

    fs::write(dir.path().join("wp-config.php"), "<?php").unwrap();
    fs::create_dir_all(dir.path().join("wp-includes")).unwrap();
    fs::write(
        dir.path().join("wp-includes").join("version.php"),
        "<?php $wp_version = '6.4.3';",
    )
    .unwrap();
    assert_eq!(
        probe_docroot_health(dir.path(), true, Some(200)),
        HealthStatus::Healthy
    );

    fs::write(dir.path().join(".maintenance"), "<?php").unwrap();
    assert_eq!(
        probe_docroot_health(dir.path(), true, Some(200)),
        HealthStatus::Maintenance
    );
}

#[test]
fn test_lifecycle_state_mapping_and_transitions() {
    assert_eq!(
        map_lifecycle_state(Some("provisioning"), &HealthStatus::Healthy),
        LifecycleState::Provisioning
    );
    assert_eq!(
        map_lifecycle_state(None, &HealthStatus::Healthy),
        LifecycleState::Running
    );
    assert_eq!(
        map_lifecycle_state(None, &HealthStatus::Maintenance),
        LifecycleState::Maintenance
    );
    assert_eq!(
        map_lifecycle_state(
            None,
            &HealthStatus::Degraded {
                reason: "404".to_string()
            }
        ),
        LifecycleState::Degraded
    );

    let s = LifecycleState::Provisioning;
    let s = transition_state(s, LifecycleEvent::ProvisionSucceeded).unwrap();
    assert_eq!(s, LifecycleState::Running);
    let s = transition_state(s, LifecycleEvent::StartUpgrade).unwrap();
    assert_eq!(s, LifecycleState::Upgrading);
    let s = transition_state(s, LifecycleEvent::UpgradeFailed).unwrap();
    assert_eq!(s, LifecycleState::Degraded);
    let s = transition_state(s, LifecycleEvent::StartRestore).unwrap();
    assert_eq!(s, LifecycleState::Restoring);
    let s = transition_state(s, LifecycleEvent::RestoreSucceeded).unwrap();
    assert_eq!(s, LifecycleState::Running);

    assert!(matches!(
        transition_state(LifecycleState::Stopped, LifecycleEvent::StartUpgrade),
        Err(LifecycleError::InvalidTransition { .. })
    ));
}
