//! Linux user block and inode quota management through quota-tools.
#![forbid(unsafe_code)]

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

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

const MAX_OUTPUT: u64 = 4 * 1024 * 1024;
const COMMAND_TIMEOUT: Duration = Duration::from_secs(30);

// Drain stdout concurrently so a full pipe cannot block the child. Stop reading
// after the limit and close the pipe, allowing the child to terminate.
fn run_command(command: &mut Command) -> Result<Vec<u8>, String> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("cannot start quota command: {e}"))?;
    let stdout = child
        .stdout
        .take()
        .ok_or("quota command stdout unavailable")?;
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let result = stdout
            .take(MAX_OUTPUT + 1)
            .read_to_end(&mut bytes)
            .map(|_| bytes);
        let _ = sender.send(result);
    });
    let deadline = Instant::now() + COMMAND_TIMEOUT;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(20)),
            result => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(match result {
                    Err(e) => format!("quota command wait failed: {e}"),
                    _ => "quota command timed out".into(),
                });
            }
        }
    };
    let bytes = receiver
        .recv_timeout(deadline.saturating_duration_since(Instant::now()))
        .map_err(|_| "quota command output timed out")?
        .map_err(|e| format!("quota command output failed: {e}"))?;
    if bytes.len() as u64 > MAX_OUTPUT {
        return Err("quota command output exceeds limit".into());
    }
    if !status.success() {
        return Err(format!("quota command exited with {status}"));
    }
    Ok(bytes)
}

impl QuotaCommand for SystemQuotaCommand {
    fn read(&self, mount: &Path, uid: u32) -> Result<QuotaLimits, String> {
        let bytes = run_command(
            Command::new("/usr/sbin/repquota")
                .env("LC_ALL", "C")
                .args(["-n", "-v", "-u", "-O", "csv"])
                .arg(mount),
        )?;
        parse_report(&String::from_utf8_lossy(&bytes), uid)
    }
    fn set(&self, mount: &Path, uid: u32, limits: QuotaLimits) -> Result<(), String> {
        run_command(
            Command::new("/usr/sbin/setquota")
                .args([
                    "-u",
                    &uid.to_string(),
                    &limits.block_soft.to_string(),
                    &limits.block_hard.to_string(),
                    &limits.inode_soft.to_string(),
                    &limits.inode_hard.to_string(),
                ])
                .arg(mount),
        )
        .map(|_| ())
    }
}

fn restore(
    runner: &dyn QuotaCommand,
    mount: &Path,
    uid: u32,
    previous: QuotaLimits,
) -> Result<(), String> {
    runner.set(mount, uid, previous)?;
    let observed = runner.read(mount, uid)?;
    if observed != previous {
        return Err("rollback readback differs".into());
    }
    Ok(())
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
        return match restore(runner, &mount, uid, previous) {
            Ok(()) => Err(format!(
                "quota change failed; previous limits verified: {error}"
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
            match restore(runner, &mount, uid, previous) {
                Ok(()) => Err(format!("{reason}; previous limits verified")),
                Err(error) => Err(format!("{reason}; rollback failed: {error}")),
            }
        }
    }
}

fn parse_report(report: &str, uid: u32) -> Result<QuotaLimits, String> {
    // A new UID can have no on-disk quota record yet. Only treat its
    // absence as unlimited after recognizing the complete CSV report header.
    let mut lines = report.lines();
    if lines.next() != Some("User,BlockStatus,FileStatus,BlockUsed,BlockSoftLimit,BlockHardLimit,BlockGrace,FileUsed,FileSoftLimit,FileHardLimit,FileGrace") {
        return Err("invalid quota report header".into());
    }
    let name = format!("#{uid}");
    let mut found = None;
    for line in lines {
        let fields: Vec<_> = line.split(',').collect();
        if fields.len() != 11
            || !fields[0]
                .strip_prefix('#')
                .is_some_and(|id| id.parse::<u32>().is_ok())
        {
            return Err("invalid quota report".into());
        }
        if fields[0] == name {
            if found.is_some() {
                return Err("ambiguous quota entry".into());
            }
            found = Some(fields);
        }
    }
    let Some(fields) = found else {
        return Ok(QuotaLimits {
            block_soft: 0,
            block_hard: 0,
            inode_soft: 0,
            inode_hard: 0,
        });
    };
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

    #[test]
    fn quota_csv_handles_new_users_without_accepting_invalid_reports() {
        let header = "User,BlockStatus,FileStatus,BlockUsed,BlockSoftLimit,BlockHardLimit,BlockGrace,FileUsed,FileSoftLimit,FileHardLimit,FileGrace\n";
        let empty = parse_report(header, 1001).unwrap();
        assert_eq!(empty.block_hard, 0);
        let report = format!("{header}#1001,ok,ok,1,6,8,,1,2,3,\n");
        let limits = parse_report(&report, 1001).unwrap();
        assert_eq!(
            (
                limits.block_soft,
                limits.block_hard,
                limits.inode_soft,
                limits.inode_hard
            ),
            (6, 8, 2, 3)
        );
        assert!(parse_report("", 1001).is_err());
        assert!(parse_report(&format!("{header}garbage\n"), 1001).is_err());
        assert!(parse_report(&format!("{report}#1001,ok,ok,1,6,8,,1,2,3,\n"), 1001).is_err());
    }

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
