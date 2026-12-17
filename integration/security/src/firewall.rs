#![forbid(unsafe_code)]

use ipnet::IpNet;
use serde::{Deserialize, Serialize};
use std::net::IpAddr;
use std::sync::Arc;
use tokio::sync::RwLock;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FirewallRule {
    pub cidr: String,
    pub action: RuleAction,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum RuleAction {
    Allow,
    Deny,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum PolicyApplyStatus {
    Pending,
    Confirmed,
    RolledBack,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PolicyApplyOutcome {
    pub revision: u64,
    pub status: PolicyApplyStatus,
    pub reason: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Firewall {
    rules: Arc<RwLock<Vec<FirewallRule>>>,
    revision: Arc<RwLock<u64>>,
}

impl Default for Firewall {
    fn default() -> Self {
        Self::new()
    }
}

impl Firewall {
    pub fn new() -> Self {
        Self {
            rules: Arc::new(RwLock::new(Vec::new())),
            revision: Arc::new(RwLock::new(0)),
        }
    }

    pub async fn current_revision(&self) -> u64 {
        *self.revision.read().await
    }

    /// Stage and apply a revisioned firewall policy with automatic rollback if
    /// management access would be blocked or if confirmation fails/times out.
    pub async fn apply_policy_with_rollback(
        &self,
        expected_revision: u64,
        new_rules: Vec<FirewallRule>,
        operator_ip: IpAddr,
        confirm_ok: bool,
    ) -> Result<PolicyApplyOutcome, String> {
        for rule in &new_rules {
            if rule.cidr.parse::<IpNet>().is_err() {
                return Err(format!("Invalid CIDR format: {}", rule.cidr));
            }
        }

        let mut rev_guard = self.revision.write().await;
        if *rev_guard != expected_revision {
            return Err(format!(
                "Revision conflict: expected {}, current {}",
                expected_revision, *rev_guard
            ));
        }

        let mut rules_guard = self.rules.write().await;
        let previous_rules = rules_guard.clone();
        *rules_guard = new_rules;

        // Verify operator management path is still allowed
        let operator_denied = rules_guard.iter().any(|rule| {
            rule.cidr
                .parse::<IpNet>()
                .map(|net| net.contains(&operator_ip) && rule.action == RuleAction::Deny)
                .unwrap_or(false)
        });

        if operator_denied || !confirm_ok {
            *rules_guard = previous_rules;
            let reason = if operator_denied {
                "Operator management path denied; rolled back".to_string()
            } else {
                "Confirmation failed or timed out; rolled back".to_string()
            };
            return Ok(PolicyApplyOutcome {
                revision: *rev_guard,
                status: PolicyApplyStatus::RolledBack,
                reason: Some(reason),
            });
        }

        *rev_guard += 1;
        Ok(PolicyApplyOutcome {
            revision: *rev_guard,
            status: PolicyApplyStatus::Confirmed,
            reason: None,
        })
    }

    pub async fn add_rule(&self, rule: FirewallRule) -> Result<(), String> {
        // Validate CIDR format
        if rule.cidr.parse::<IpNet>().is_err() {
            return Err("Invalid CIDR format".to_string());
        }

        let mut rules = self.rules.write().await;
        rules.push(rule);
        Ok(())
    }

    pub async fn get_rules(&self) -> Vec<FirewallRule> {
        let rules = self.rules.read().await;
        rules.clone()
    }

    pub async fn check_ip(&self, ip: IpAddr) -> RuleAction {
        let rules = self.rules.read().await;
        for rule in rules.iter() {
            if let Ok(net) = rule.cidr.parse::<IpNet>() {
                if net.contains(&ip) {
                    return rule.action.clone();
                }
            }
        }
        RuleAction::Allow // Default action
    }
}
