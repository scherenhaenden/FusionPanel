//! Linux user block and inode quota management through quota-tools.
#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};
use std::process::Command;

/// Kernel quota limits in 1 KiB blocks and inode counts. Zero means unlimited.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QuotaLimits {
    pub block_soft: u64,
    pub block_hard: u64,
    pub inode_soft: u64,
    pub inode_hard: u64,
}

impl QuotaLimits {
    fn validate(self) -> Result<(), String> {
        if (self.block_hard != 0 && self.block_soft > self.block_hard)
            || (self.inode_hard != 0 && self.inode_soft > self.inode_hard)
        {
            return Err("soft quota exceeds hard quota".into());
        }
        Ok(())
    }
}

/// Runs a fixed executable without a shell. Injectable for boundary tests.
pub trait QuotaCommand: Send + Sync {
    fn set(&self, mount: &Path, uid: u32, limits: QuotaLimits) -> Result<(), String>;
}

pub struct SystemQuotaCommand;

impl QuotaCommand for SystemQuotaCommand {
    fn set(&self, mount: &Path, uid: u32, limits: QuotaLimits) -> Result<(), String> {
        let output = Command::new("/usr/sbin/setquota")
            .args([
                "-u",
                &uid.to_string(),
                &limits.block_soft.to_string(),
                &limits.block_hard.to_string(),
                &limits.inode_soft.to_string(),
                &limits.inode_hard.to_string(),
            ])
            .arg(mount)
            .output()
            .map_err(|e| format!("cannot run setquota: {e}"))?;
        if !output.status.success() {
            return Err(format!("setquota failed with status {}", output.status));
        }
        Ok(())
    }
}

/// Apply limits to a non-root UID on an explicitly configured mount point.
/// The caller must supply the previously observed limits for recovery.
/// `allowed_mount` is trusted agent configuration, never request input.
pub fn apply_user_quota(
    runner: &dyn QuotaCommand,
    allowed_mount: &Path,
    requested_mount: &Path,
    uid: u32,
    limits: QuotaLimits,
    previous: QuotaLimits,
) -> Result<(), String> {
    if uid == 0 {
        return Err("refusing quota changes for root".into());
    }
    let mount = validate_mount(allowed_mount, requested_mount)?;
    limits.validate()?;
    previous.validate()?;
    if let Err(error) = runner.set(&mount, uid, limits) {
        return match runner.set(&mount, uid, previous) {
            Ok(()) => Err(format!(
                "quota change failed; previous limits restored: {error}"
            )),
            Err(rollback) => Err(format!(
                "quota change failed: {error}; rollback failed: {rollback}"
            )),
        };
    }
    Ok(())
}

fn validate_mount(allowed: &Path, requested: &Path) -> Result<PathBuf, String> {
    if !allowed.is_absolute() || !requested.is_absolute() || allowed != requested {
        return Err("quota mount must match the configured absolute path".into());
    }
    let resolved =
        std::fs::canonicalize(allowed).map_err(|e| format!("invalid quota mount: {e}"))?;
    if resolved != allowed || resolved == Path::new("/") || !resolved.is_dir() {
        return Err("quota mount must be a canonical non-root directory".into());
    }
    Ok(resolved)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    struct Recorder(Mutex<Vec<QuotaLimits>>);
    impl QuotaCommand for Recorder {
        fn set(&self, _: &Path, _: u32, limits: QuotaLimits) -> Result<(), String> {
            let mut calls = self.0.lock().unwrap();
            calls.push(limits);
            if calls.len() == 1 {
                Err("failure".into())
            } else {
                Ok(())
            }
        }
    }

    #[test]
    fn failed_change_attempts_restore() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().canonicalize().unwrap();
        let old = QuotaLimits {
            block_soft: 1,
            block_hard: 2,
            inode_soft: 0,
            inode_hard: 0,
        };
        let new = QuotaLimits {
            block_soft: 3,
            block_hard: 4,
            ..old
        };
        let runner = Recorder(Mutex::new(Vec::new()));
        assert!(apply_user_quota(&runner, &path, &path, 1000, new, old).is_err());
        assert_eq!(*runner.0.lock().unwrap(), vec![new, old]);
    }

    #[test]
    fn reject_invalid_limits_and_root() {
        let bad = QuotaLimits {
            block_soft: 2,
            block_hard: 1,
            inode_soft: 0,
            inode_hard: 0,
        };
        assert!(bad.validate().is_err());
        let runner = Recorder(Mutex::new(Vec::new()));
        assert!(apply_user_quota(&runner, Path::new("/"), Path::new("/"), 0, bad, bad).is_err());
        assert!(runner.0.lock().unwrap().is_empty());
    }
}
