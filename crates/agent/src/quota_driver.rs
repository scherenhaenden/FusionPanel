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
    fn read(&self, mount: &Path, uid: u32) -> Result<QuotaLimits, String>;
    fn set(&self, mount: &Path, uid: u32, limits: QuotaLimits) -> Result<(), String>;
}

pub struct SystemQuotaCommand;

impl QuotaCommand for SystemQuotaCommand {
    fn read(&self, mount: &Path, uid: u32) -> Result<QuotaLimits, String> {
        let output = Command::new("/usr/sbin/repquota")
            .env("LC_ALL", "C")
            .args(["-n", "-v", "-u", "-O", "csv"])
            .arg(mount)
            .output()
            .map_err(|e| format!("cannot run repquota: {e}"))?;
        if !output.status.success() {
            return Err(format!("repquota failed with status {}", output.status));
        }
        parse_report(&String::from_utf8_lossy(&output.stdout), uid)
    }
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
/// Read previous limits from the kernel before changing them.
/// `allowed_mount` is trusted agent configuration, never request input.
pub fn apply_user_quota(
    runner: &dyn QuotaCommand,
    allowed_mount: &Path,
    requested_mount: &Path,
    uid: u32,
    limits: QuotaLimits,
) -> Result<(), String> {
    if uid == 0 {
        return Err("refusing quota changes for root".into());
    }
    let mount = validate_mount(allowed_mount, requested_mount)?;
    limits.validate()?;
    let previous = runner.read(&mount, uid)?;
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
    match runner.read(&mount, uid) {
        Ok(observed) if observed == limits => Ok(()),
        result => {
            let reason = match result {
                Ok(_) => "quota readback differs".to_string(),
                Err(error) => format!("quota readback failed: {error}"),
            };
            match runner.set(&mount, uid, previous) {
                Ok(()) => Err(format!("{reason}; previous limits reapplied")),
                Err(error) => Err(format!("{reason}; rollback failed: {error}")),
            }
        }
    }
}

fn parse_report(report: &str, uid: u32) -> Result<QuotaLimits, String> {
    let name = format!("#{uid}");
    let mut matches = report
        .lines()
        .filter(|line| line.split(',').next() == Some(name.as_str()));
    let line = matches.next().ok_or("quota entry not found")?;
    if matches.next().is_some() {
        return Err("ambiguous quota entry".into());
    }
    let fields: Vec<_> = line.split(',').collect();
    if fields.len() != 11 {
        return Err("invalid quota report".into());
    }
    let number = |index: usize| {
        fields[index]
            .parse::<u64>()
            .map_err(|_| "invalid quota limit".to_string())
    };
    Ok(QuotaLimits {
        block_soft: number(4)?,
        block_hard: number(5)?,
        inode_soft: number(8)?,
        inode_hard: number(9)?,
    })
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
        fn read(&self, _: &Path, _: u32) -> Result<QuotaLimits, String> {
            Ok(QuotaLimits {
                block_soft: 1,
                block_hard: 2,
                inode_soft: 0,
                inode_hard: 0,
            })
        }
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
        assert!(apply_user_quota(&runner, &path, &path, 1000, new).is_err());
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
        assert!(apply_user_quota(&runner, Path::new("/"), Path::new("/"), 0, bad).is_err());
        assert!(runner.0.lock().unwrap().is_empty());
    }
}
