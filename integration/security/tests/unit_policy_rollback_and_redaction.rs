// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2024 FusionPanel

#![forbid(unsafe_code)]

use security::audit::{AuditLog, AuditRecord};
use security::firewall::{Firewall, FirewallRule, PolicyApplyStatus, RuleAction};
use std::net::IpAddr;

#[tokio::test]
async fn test_firewall_policy_apply_and_automatic_rollback() {
    let fw = Firewall::new();
    let operator_ip: IpAddr = "10.0.0.10".parse().unwrap();

    let baseline = vec![FirewallRule {
        cidr: "10.0.0.0/24".to_string(),
        action: RuleAction::Allow,
    }];
    let res = fw
        .apply_policy_with_rollback(0, baseline.clone(), operator_ip, true)
        .await
        .unwrap();
    assert_eq!(res.status, PolicyApplyStatus::Confirmed);
    assert_eq!(res.revision, 1);

    // Stale revision must be rejected
    let stale = fw
        .apply_policy_with_rollback(0, baseline, operator_ip, true)
        .await;
    assert!(stale.is_err());

    // Confirmation timeout/failure triggers automatic rollback to revision 1 rules
    let bad_rules = vec![FirewallRule {
        cidr: "192.168.1.0/24".to_string(),
        action: RuleAction::Deny,
    }];
    let rolled_back = fw
        .apply_policy_with_rollback(1, bad_rules, operator_ip, false)
        .await
        .unwrap();
    assert_eq!(rolled_back.status, PolicyApplyStatus::RolledBack);
    assert_eq!(rolled_back.revision, 1);
    assert_eq!(fw.get_rules().await.len(), 1);
    assert_eq!(fw.get_rules().await[0].cidr, "10.0.0.0/24");

    // Denying operator management path also triggers automatic rollback
    let lockout_rules = vec![FirewallRule {
        cidr: "10.0.0.0/24".to_string(),
        action: RuleAction::Deny,
    }];
    let lockout_res = fw
        .apply_policy_with_rollback(1, lockout_rules, operator_ip, true)
        .await
        .unwrap();
    assert_eq!(lockout_res.status, PolicyApplyStatus::RolledBack);
    assert_eq!(fw.check_ip(operator_ip).await, RuleAction::Allow);
}

#[tokio::test]
async fn test_audit_log_redacts_secret_material() {
    let log = AuditLog::new();
    let canary = "fp_live_super_secret_token_987654";

    log.log_redacted(
        AuditRecord {
            timestamp: chrono::Utc::now(),
            action: format!("SECRET_ROTATED token={canary}"),
            ip_address: Some("10.0.0.10".to_string()),
            resource: Some(format!("service:db:{canary}")),
            success: true,
        },
        &[canary],
    )
    .await;

    let records = log.get_records().await;
    assert_eq!(records.len(), 1);
    assert!(!records[0].action.contains(canary));
    assert!(records[0].action.contains("[REDACTED]"));
    assert!(!records[0].resource.as_ref().unwrap().contains(canary));
}
