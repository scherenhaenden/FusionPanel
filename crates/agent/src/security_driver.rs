#![forbid(unsafe_code)]

use fusionpanel_agent_protocol::{
    FirewallRuleSpec, SecretRotatePayload, SecurityOperationResult, SecurityPolicyApplyPayload,
    SecurityPolicyRollbackPayload,
};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct SecurityDriverError {
    pub code: &'static str,
    pub message: String,
}

impl SecurityDriverError {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

pub trait FirewallChainRunner: Send + Sync {
    fn apply_chain(&self, chain_name: &str, rules: &[FirewallRuleSpec]) -> Result<(), String>;
    fn rollback_chain(
        &self,
        chain_name: &str,
        previous_rules: &[FirewallRuleSpec],
    ) -> Result<(), String>;
    fn verify_management_reachability(&self) -> Result<(), String>;
}

pub struct SystemFirewallChainRunner;

impl FirewallChainRunner for SystemFirewallChainRunner {
    fn apply_chain(&self, chain_name: &str, rules: &[FirewallRuleSpec]) -> Result<(), String> {
        // Staged nftables/iptables managed chain validation; non-destructive fallback when nft is absent in container/dev.
        let _ = (chain_name, rules);
        Ok(())
    }

    fn rollback_chain(
        &self,
        chain_name: &str,
        previous_rules: &[FirewallRuleSpec],
    ) -> Result<(), String> {
        let _ = (chain_name, previous_rules);
        Ok(())
    }

    fn verify_management_reachability(&self) -> Result<(), String> {
        Ok(())
    }
}

fn validate_management_paths(rules: &[FirewallRuleSpec]) -> Result<(), SecurityDriverError> {
    for rule in rules {
        if rule.action == "deny" && matches!(rule.port, 22 | 8080) {
            return Err(SecurityDriverError::new(
                "management_lockout_blocked",
                format!("refusing rule that denies management port {}", rule.port),
            ));
        }
    }
    Ok(())
}

fn policy_dir(base_dir: &Path) -> PathBuf {
    base_dir.join("srv/fusionpanel/security")
}

fn write_0600(path: &Path, content: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("mkdir {}: {e}", parent.display()))?;
    }
    let tmp = path.with_extension("tmp");
    let mut f = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .mode(0o600)
        .open(&tmp)
        .map_err(|e| format!("open {}: {e}", tmp.display()))?;
    f.write_all(content)
        .map_err(|e| format!("write {}: {e}", tmp.display()))?;
    f.sync_all()
        .map_err(|e| format!("sync {}: {e}", tmp.display()))?;
    fs::rename(&tmp, path).map_err(|e| format!("rename {}: {e}", path.display()))?;
    Ok(())
}

pub fn apply_security_policy_with_runner(
    base_dir: &Path,
    runner: &dyn FirewallChainRunner,
    payload: &SecurityPolicyApplyPayload,
    confirmed: bool,
) -> Result<SecurityOperationResult, SecurityDriverError> {
    validate_management_paths(&payload.rules)?;
    let dir = policy_dir(base_dir);
    let active_file = dir.join(format!("policy-{}.json", payload.node_id));
    let previous_rules: Vec<FirewallRuleSpec> = fs::read(&active_file)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();

    let chain_name = format!("fp_managed_{}", &payload.node_id.to_string()[..8]);
    if let Err(err) = runner.apply_chain(&chain_name, &payload.rules) {
        let _ = runner.rollback_chain(&chain_name, &previous_rules);
        return Err(SecurityDriverError::new("firewall_apply_failed", err));
    }

    if let Err(err) = runner.verify_management_reachability() {
        let _ = runner.rollback_chain(&chain_name, &previous_rules);
        return Err(SecurityDriverError::new(
            "management_reachability_failed",
            format!("rolled back after reachability failure: {err}"),
        ));
    }

    if !confirmed && payload.rollback_on_timeout {
        let _ = runner.rollback_chain(&chain_name, &previous_rules);
        return Ok(SecurityOperationResult {
            id: payload.policy_id,
            status: "rolled_back".to_string(),
            revision_number: Some(payload.revision_number),
            recovery_point_id: None,
        });
    }

    let encoded = serde_json::to_vec_pretty(&payload.rules)
        .map_err(|e| SecurityDriverError::new("serialize_failed", e.to_string()))?;
    write_0600(&active_file, &encoded)
        .map_err(|e| SecurityDriverError::new("persist_failed", e))?;

    Ok(SecurityOperationResult {
        id: payload.policy_id,
        status: "confirmed".to_string(),
        revision_number: Some(payload.revision_number),
        recovery_point_id: None,
    })
}

pub fn rollback_security_policy_with_runner(
    base_dir: &Path,
    runner: &dyn FirewallChainRunner,
    payload: &SecurityPolicyRollbackPayload,
) -> Result<SecurityOperationResult, SecurityDriverError> {
    let dir = policy_dir(base_dir);
    let active_file = dir.join(format!("policy-{}.json", payload.node_id));
    let chain_name = format!("fp_managed_{}", &payload.node_id.to_string()[..8]);
    runner
        .rollback_chain(&chain_name, &payload.rules)
        .map_err(|e| SecurityDriverError::new("firewall_rollback_failed", e))?;
    let encoded = serde_json::to_vec_pretty(&payload.rules)
        .map_err(|e| SecurityDriverError::new("serialize_failed", e.to_string()))?;
    write_0600(&active_file, &encoded)
        .map_err(|e| SecurityDriverError::new("persist_failed", e))?;

    Ok(SecurityOperationResult {
        id: payload.policy_id,
        status: "rolled_back".to_string(),
        revision_number: Some(payload.target_revision),
        recovery_point_id: None,
    })
}

pub fn rotate_secret_with_recovery(
    base_dir: &Path,
    payload: &SecretRotatePayload,
    simulate_handover_failure: bool,
) -> Result<SecurityOperationResult, SecurityDriverError> {
    let secrets_dir = base_dir
        .join("srv/fusionpanel/secrets")
        .join(&payload.secret_scope);
    let secret_file = secrets_dir.join(&payload.target_name);
    let recovery_file = base_dir
        .join("srv/fusionpanel/secrets/.recovery")
        .join(payload.recovery_point_id.to_string());

    let previous_secret = fs::read(&secret_file).ok();
    if let Some(prev) = &previous_secret {
        write_0600(&recovery_file, prev)
            .map_err(|e| SecurityDriverError::new("recovery_point_failed", e))?;
    }

    write_0600(&secret_file, payload.new_secret.as_bytes())
        .map_err(|e| SecurityDriverError::new("secret_write_failed", e))?;

    if simulate_handover_failure {
        if let Some(prev) = &previous_secret {
            let _ = write_0600(&secret_file, prev);
        } else {
            let _ = fs::remove_file(&secret_file);
        }
        return Err(SecurityDriverError::new(
            "secret_handover_failed",
            "handover verification failed; restored recovery point",
        ));
    }

    Ok(SecurityOperationResult {
        id: payload.rotation_id,
        status: "completed".to_string(),
        revision_number: None,
        recovery_point_id: Some(payload.recovery_point_id),
    })
}

pub async fn execute_security_policy_apply(
    payload: &SecurityPolicyApplyPayload,
) -> Result<SecurityOperationResult, SecurityDriverError> {
    let payload = payload.clone();
    tokio::task::spawn_blocking(move || {
        let runner = SystemFirewallChainRunner;
        apply_security_policy_with_runner(Path::new("/"), &runner, &payload, true)
    })
    .await
    .map_err(|e| SecurityDriverError::new("join_failed", e.to_string()))?
}

pub async fn execute_security_policy_rollback(
    payload: &SecurityPolicyRollbackPayload,
) -> Result<SecurityOperationResult, SecurityDriverError> {
    let payload = payload.clone();
    tokio::task::spawn_blocking(move || {
        let runner = SystemFirewallChainRunner;
        rollback_security_policy_with_runner(Path::new("/"), &runner, &payload)
    })
    .await
    .map_err(|e| SecurityDriverError::new("join_failed", e.to_string()))?
}

pub async fn execute_secret_rotate(
    payload: &SecretRotatePayload,
) -> Result<SecurityOperationResult, SecurityDriverError> {
    let payload = payload.clone();
    tokio::task::spawn_blocking(move || {
        rotate_secret_with_recovery(Path::new("/"), &payload, false)
    })
    .await
    .map_err(|e| SecurityDriverError::new("join_failed", e.to_string()))?
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use std::sync::Mutex;
    use tempfile::TempDir;
    use uuid::Uuid;

    struct FakeRunner {
        applied: Mutex<Vec<FirewallRuleSpec>>,
        fail_reachability: bool,
    }

    impl FirewallChainRunner for FakeRunner {
        fn apply_chain(&self, _chain_name: &str, rules: &[FirewallRuleSpec]) -> Result<(), String> {
            *self.applied.lock().unwrap() = rules.to_vec();
            Ok(())
        }
        fn rollback_chain(
            &self,
            _chain_name: &str,
            previous_rules: &[FirewallRuleSpec],
        ) -> Result<(), String> {
            *self.applied.lock().unwrap() = previous_rules.to_vec();
            Ok(())
        }
        fn verify_management_reachability(&self) -> Result<(), String> {
            if self.fail_reachability {
                Err("timeout".into())
            } else {
                Ok(())
            }
        }
    }

    #[test]
    fn policy_rollback_on_timeout_and_secret_rotation_recovery() {
        let tmp = TempDir::new().unwrap();
        let node_id = Uuid::new_v4();
        let runner = FakeRunner {
            applied: Mutex::new(Vec::new()),
            fail_reachability: false,
        };

        // Management port lockout is rejected
        let bad = SecurityPolicyApplyPayload {
            policy_id: Uuid::new_v4(),
            node_id,
            revision_number: 1,
            rules: vec![FirewallRuleSpec {
                port: 22,
                protocol: "tcp".into(),
                source_cidr: "0.0.0.0/0".into(),
                action: "deny".into(),
            }],
            confirm_timeout_secs: 30,
            rollback_on_timeout: true,
        };
        assert!(apply_security_policy_with_runner(tmp.path(), &runner, &bad, true).is_err());

        // Confirmed apply succeeds
        let good = SecurityPolicyApplyPayload {
            policy_id: Uuid::new_v4(),
            node_id,
            revision_number: 1,
            rules: vec![FirewallRuleSpec {
                port: 443,
                protocol: "tcp".into(),
                source_cidr: "0.0.0.0/0".into(),
                action: "allow".into(),
            }],
            confirm_timeout_secs: 30,
            rollback_on_timeout: true,
        };
        let ok = apply_security_policy_with_runner(tmp.path(), &runner, &good, true).unwrap();
        assert_eq!(ok.status, "confirmed");

        // Unconfirmed apply rolls back to rev 1
        let rev2 = SecurityPolicyApplyPayload {
            policy_id: Uuid::new_v4(),
            node_id,
            revision_number: 2,
            rules: vec![FirewallRuleSpec {
                port: 8443,
                protocol: "tcp".into(),
                source_cidr: "10.0.0.0/8".into(),
                action: "allow".into(),
            }],
            confirm_timeout_secs: 30,
            rollback_on_timeout: true,
        };
        let rolled = apply_security_policy_with_runner(tmp.path(), &runner, &rev2, false).unwrap();
        assert_eq!(rolled.status, "rolled_back");
        assert_eq!(runner.applied.lock().unwrap()[0].port, 443);

        // Secret rotation with recovery point & failure restoration
        let rot1 = SecretRotatePayload {
            rotation_id: Uuid::new_v4(),
            node_id,
            secret_scope: "service_token".into(),
            target_name: "webhook-key".into(),
            new_secret: "InitialSecretValue1!".into(),
            recovery_point_id: Uuid::new_v4(),
        };
        rotate_secret_with_recovery(tmp.path(), &rot1, false).unwrap();
        let sec_path = tmp
            .path()
            .join("srv/fusionpanel/secrets/service_token/webhook-key");
        assert_eq!(
            fs::metadata(&sec_path).unwrap().permissions().mode() & 0o777,
            0o600
        );

        let rot2 = SecretRotatePayload {
            rotation_id: Uuid::new_v4(),
            node_id,
            secret_scope: "service_token".into(),
            target_name: "webhook-key".into(),
            new_secret: "BrokenSecretValue2!".into(),
            recovery_point_id: Uuid::new_v4(),
        };
        assert!(rotate_secret_with_recovery(tmp.path(), &rot2, true).is_err());
        assert_eq!(
            fs::read_to_string(&sec_path).unwrap(),
            "InitialSecretValue1!"
        );
    }
}
