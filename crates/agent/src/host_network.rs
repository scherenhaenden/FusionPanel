#![forbid(unsafe_code)]

//! Host bandwidth controls. Only use tc on explicitly dedicated interfaces.
//! Nginx snippets must be included in the intended location by the operator.

use std::fs;
use std::io::{Read, Seek, SeekFrom, Write};
use std::os::unix::fs::{chown, MetadataExt, PermissionsExt};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[derive(Clone, Debug)]
pub struct DedicatedInterface(String);

impl DedicatedInterface {
    /// Caller must establish exclusive ownership of the interface.
    pub fn new(name: &str) -> Result<Self, String> {
        if name.is_empty()
            || name.len() > 15
            || name.starts_with('-')
            || !name
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"_.-".contains(&c))
        {
            return Err("invalid network interface name".into());
        }
        Ok(Self(name.to_owned()))
    }
}

fn run(program: &str, args: &[&str]) -> Result<Vec<u8>, String> {
    // Use a file instead of a pipe so a verbose child cannot deadlock.
    let mut output = tempfile::tempfile().map_err(|e| e.to_string())?;
    let stdout = output.try_clone().map_err(|e| e.to_string())?;
    let mut child = Command::new(program)
        .args(args)
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::from(stdout))
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("{program}: {e}"))?;
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(Some(status)) => return Err(format!("{program} exited with {status}")),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(25)),
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("{program} timed out"));
            }
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("{program}: {e}"));
            }
        }
    }
    output.seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    output
        .take(1_048_577)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > 1_048_576 {
        return Err(format!("{program} output exceeds limit"));
    }
    Ok(bytes)
}

fn root_kind(device: &DedicatedInterface) -> Result<(String, String), String> {
    let data = run("tc", &["-j", "qdisc", "show", "dev", &device.0])?;
    let entries: serde_json::Value =
        serde_json::from_slice(&data).map_err(|e| format!("invalid tc output: {e}"))?;
    let entries = entries.as_array().ok_or("invalid tc qdisc list")?;
    let root = entries.iter().find(|e| e["root"] == true);
    match root {
        None => Ok(("none".into(), "".into())),
        Some(r) => Ok((
            r["kind"].as_str().unwrap_or("").into(),
            r["handle"].as_str().unwrap_or("").into(),
        )),
    }
}

/// Managed egress rate in bits per second and burst size in bytes.
#[derive(Clone, Copy, Debug)]
pub struct EgressLimit {
    pub rate_bps: u64,
    pub burst_bytes: u64,
}

// Older iproute2 releases print class output as text even with -j.
fn parse_tc_rate(raw: &str) -> Option<u64> {
    let (number, multiplier) = [
        ("Tbit", 1_000_000_000_000_f64),
        ("Gbit", 1_000_000_000.0),
        ("Mbit", 1_000_000.0),
        ("Kbit", 1_000.0),
        ("bit", 1.0),
    ]
    .into_iter()
    .find_map(|(suffix, scale)| raw.strip_suffix(suffix).map(|n| (n, scale)))?;
    let value = number.parse::<f64>().ok()? * multiplier;
    (value.is_finite() && value >= 1.0 && value <= u64::MAX as f64).then_some(value.round() as u64)
}

fn verify_class(device: &DedicatedInterface, limit: EgressLimit) -> Result<(), String> {
    let bytes = run("tc", &["class", "show", "dev", &device.0])?;
    let text = std::str::from_utf8(&bytes).map_err(|_| "invalid tc class output")?;
    let mut matches = text.lines().filter(|line| {
        let mut words = line.split_whitespace();
        words.next() == Some("class")
            && words.next() == Some("htb")
            && words.next() == Some("7f00:1")
    });
    let line = matches.next().ok_or("managed HTB class missing")?;
    if matches.next().is_some() {
        return Err("ambiguous HTB class".into());
    }
    let words: Vec<_> = line.split_whitespace().collect();
    let rate = |key| {
        words
            .windows(2)
            .find(|pair| pair[0] == key)
            .and_then(|pair| parse_tc_rate(pair[1]))
            .ok_or("HTB rate unavailable")
    };
    let expected = limit.rate_bps / 8 * 8;
    if rate("rate")?.abs_diff(expected) > 8 || rate("ceil")?.abs_diff(expected) > 8 {
        return Err("managed HTB rate differs from requested rate".into());
    }
    Ok(())
}

/// Apply an egress HTB limit. A previous managed limit is required to recover
/// an existing managed qdisc. Foreign root qdiscs are never replaced.
pub fn apply_egress(
    device: &DedicatedInterface,
    limit: EgressLimit,
    previous_managed: Option<EgressLimit>,
) -> Result<(), String> {
    let valid = |v: EgressLimit| v.rate_bps > 0 && v.burst_bytes > 0;
    if !valid(limit) || previous_managed.is_some_and(|v| !valid(v)) {
        return Err("rate and burst must be positive".into());
    }
    let (kind, handle) = root_kind(device)?;
    let managed = kind == "htb" && handle == "7f00:";
    if !(managed && previous_managed.is_some()
        || !managed && previous_managed.is_none() && matches!(kind.as_str(), "none" | "noqueue"))
    {
        return Err("refusing to replace an unknown root qdisc".into());
    }
    if let Some(previous) = previous_managed {
        verify_class(device, previous)?;
    }
    let install = |limit: EgressLimit| -> Result<(), String> {
        let rate = format!("{}bit", limit.rate_bps);
        let burst = limit.burst_bytes.to_string();
        run(
            "tc",
            &[
                "class", "replace", "dev", &device.0, "parent", "7f00:", "classid", "7f00:1",
                "htb", "rate", &rate, "ceil", &rate, "burst", &burst,
            ],
        )?;
        verify_class(device, limit)
    };
    if !managed {
        // A failure here leaves the original root untouched.
        run(
            "tc",
            &[
                "qdisc", "replace", "dev", &device.0, "root", "handle", "7f00:", "htb", "default",
                "1",
            ],
        )?;
    }
    if let Err(error) = install(limit) {
        let recovery = match previous_managed {
            Some(limit) => install(limit),
            None => run(
                "tc",
                &["qdisc", "del", "dev", &device.0, "root", "handle", "7f00:"],
            )
            .map(|_| ()),
        };
        return Err(match recovery {
            Ok(()) => format!("apply failed; recovery completed: {error}"),
            Err(e) => format!("apply failed: {error}; recovery failed: {e}"),
        });
    }
    Ok(())
}

/// Restore the previous managed limit, or remove our qdisc if none existed.
/// Refuses to touch a qdisc whose current state differs from the expected one.
pub fn restore_egress(
    device: &DedicatedInterface,
    current: EgressLimit,
    previous: Option<EgressLimit>,
) -> Result<(), String> {
    let (kind, handle) = root_kind(device)?;
    if kind != "htb" || handle != "7f00:" {
        return Err("refusing to restore an unknown root qdisc".into());
    }
    verify_class(device, current)?;
    match previous {
        Some(limit) => apply_egress(device, limit, Some(current)),
        None => {
            run(
                "tc",
                &["qdisc", "del", "dev", &device.0, "root", "handle", "7f00:"],
            )?;
            let (kind, _) = root_kind(device)?;
            if !matches!(kind.as_str(), "none" | "noqueue") {
                return Err("root qdisc remains after removal".into());
            }
            Ok(())
        }
    }
}

/// Update an operator-owned Nginx include atomically, validate the full
/// configuration and reload. The parent directory must be trusted.
pub fn apply_nginx_rate(include: &Path, bytes_per_second: u32) -> Result<(), String> {
    if !include.is_absolute() || bytes_per_second == 0 {
        return Err("absolute managed include and positive rate required".into());
    }
    let parent = include.parent().ok_or("missing include directory")?;
    let old = match fs::symlink_metadata(include) {
        Ok(meta) if meta.file_type().is_file() => {
            let bytes = fs::read(include).map_err(|e| format!("read include: {e}"))?;
            Some((bytes, meta.uid(), meta.gid(), meta.mode() & 0o7777))
        }
        Ok(_) => return Err("managed include must be a regular file".into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(format!("inspect include: {e}")),
    };
    let write = |bytes: &[u8]| -> Result<(), String> {
        let mut tmp = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
        tmp.write_all(bytes).map_err(|e| e.to_string())?;
        if let Some((_, uid, gid, mode)) = &old {
            let meta = tmp.as_file().metadata().map_err(|e| e.to_string())?;
            if meta.uid() != *uid || meta.gid() != *gid {
                chown(tmp.path(), Some(*uid), Some(*gid))
                    .map_err(|e| format!("preserve include ownership: {e}"))?;
            }
            tmp.as_file()
                .set_permissions(fs::Permissions::from_mode(*mode))
                .map_err(|e| e.to_string())?;
        } else {
            tmp.as_file()
                .set_permissions(fs::Permissions::from_mode(0o644))
                .map_err(|e| e.to_string())?;
        }
        tmp.as_file().sync_all().map_err(|e| e.to_string())?;
        tmp.persist(include).map_err(|e| e.to_string())?;
        Ok(())
    };
    write(format!("limit_rate {bytes_per_second};\n").as_bytes())?;
    let result = run("nginx", &["-t"]).and_then(|_| run("nginx", &["-s", "reload"]));
    if let Err(error) = result {
        let restore = match &old {
            Some((bytes, ..)) => write(bytes),
            None => fs::remove_file(include).map_err(|e| e.to_string()),
        };
        let recovery = restore
            .and_then(|_| run("nginx", &["-t"]))
            .and_then(|_| run("nginx", &["-s", "reload"]));
        return Err(match recovery {
            Ok(_) => format!(
                "nginx failed; restored configuration validated and reload requested: {error}"
            ),
            Err(e) => format!("nginx failed: {error}; recovery failed: {e}"),
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_tc_rate_units() {
        assert_eq!(parse_tc_rate("1000Kbit"), Some(1_000_000));
        assert_eq!(parse_tc_rate("1Mbit"), Some(1_000_000));
        assert_eq!(parse_tc_rate("1.5Gbit"), Some(1_500_000_000));
        assert_eq!(parse_tc_rate("unknown"), None);
    }
    #[test]
    fn rejects_invalid_interface_names() {
        for name in ["", "-x", "eth0;id", "a/b", "0123456789012345"] {
            assert!(DedicatedInterface::new(name).is_err());
        }
        assert!(DedicatedInterface::new("fp-veth_1").is_ok());
    }
    #[test]
    fn rejects_invalid_rates_before_host_commands() {
        let device = DedicatedInterface::new("fp-veth").unwrap();
        assert!(apply_egress(
            &device,
            EgressLimit {
                rate_bps: 0,
                burst_bytes: 1
            },
            None
        )
        .is_err());
        assert!(apply_nginx_rate(Path::new("/unused"), 0).is_err());
    }
}
