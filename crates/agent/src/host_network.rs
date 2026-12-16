#![forbid(unsafe_code)]

//! Host bandwidth controls. Only use tc on explicitly dedicated interfaces.
//! Nginx snippets must be included in the intended location by the operator.

use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::Command;

#[derive(Clone, Debug)]
pub struct DedicatedInterface(String);

impl DedicatedInterface {
    /// Caller must establish exclusive ownership of the interface.
    pub fn new(name: &str) -> Result<Self, String> {
        if name.is_empty() || name.len() > 15 || name.starts_with('-')
            || !name.bytes().all(|c| c.is_ascii_alphanumeric() || b"_.-".contains(&c))
        {
            return Err("invalid network interface name".into());
        }
        Ok(Self(name.to_owned()))
    }
}

fn run(program: &str, args: &[&str]) -> Result<Vec<u8>, String> {
    let output = Command::new(program).args(args).output()
        .map_err(|e| format!("{program}: {e}"))?;
    if !output.status.success() {
        return Err(format!("{program} exited with {}", output.status));
    }
    Ok(output.stdout)
}

fn root_kind(device: &DedicatedInterface) -> Result<(String, String), String> {
    let data = run("tc", &["-j", "qdisc", "show", "dev", &device.0])?;
    let entries: serde_json::Value = serde_json::from_slice(&data)
        .map_err(|e| format!("invalid tc output: {e}"))?;
    let entries = entries.as_array().ok_or("invalid tc qdisc list")?;
    let root = entries.iter().find(|e| e["root"] == true);
    match root {
        None => Ok(("none".into(), "".into())),
        Some(r) => Ok((r["kind"].as_str().unwrap_or("").into(),
                       r["handle"].as_str().unwrap_or("").into())),
    }
}

/// Managed egress rate in bits per second and burst size in bytes.
#[derive(Clone, Copy, Debug)]
pub struct EgressLimit {
    pub rate_bps: u64,
    pub burst_bytes: u64,
}

/// Apply an egress HTB limit. A previous managed limit is required to recover
/// an existing managed qdisc. Foreign root qdiscs are never replaced.
pub fn apply_egress(device: &DedicatedInterface, limit: EgressLimit,
                    previous_managed: Option<EgressLimit>) -> Result<(), String> {
    let valid = |v: EgressLimit| v.rate_bps > 0 && v.burst_bytes > 0;
    if !valid(limit) || previous_managed.is_some_and(|v| !valid(v)) {
        return Err("rate and burst must be positive".into());
    }
    let (kind, handle) = root_kind(device)?;
    let managed = kind == "htb" && handle == "7f00:";
    if !(managed && previous_managed.is_some()
        || !managed && previous_managed.is_none()
            && matches!(kind.as_str(), "none" | "noqueue"))
    {
        return Err("refusing to replace an unknown root qdisc".into());
    }
    let install = |limit: EgressLimit| -> Result<(), String> {
        let rate = format!("{}bit", limit.rate_bps);
        let burst = limit.burst_bytes.to_string();
        run("tc", &["qdisc", "replace", "dev", &device.0, "root",
            "handle", "7f00:", "htb", "default", "1"])?;
        run("tc", &["class", "replace", "dev", &device.0, "parent", "7f00:",
            "classid", "7f00:1", "htb", "rate", &rate, "ceil", &rate,
            "burst", &burst])?;
        Ok(())
    };
    if let Err(error) = install(limit) {
        let recovery = match previous_managed {
            Some(limit) => install(limit),
            None => run("tc", &["qdisc", "del", "dev", &device.0, "root",
                "handle", "7f00:"]).map(|_| ()),
        };
        return Err(match recovery {
            Ok(()) => format!("apply failed; recovery completed: {error}"),
            Err(e) => format!("apply failed: {error}; recovery failed: {e}"),
        });
    }
    Ok(())
}

/// Update an operator-owned Nginx include atomically, validate the full
/// configuration and reload. The parent directory must be trusted.
pub fn apply_nginx_rate(include: &Path, bytes_per_second: u32) -> Result<(), String> {
    if !include.is_absolute() || bytes_per_second == 0 {
        return Err("absolute managed include and positive rate required".into());
    }
    let parent = include.parent().ok_or("missing include directory")?;
    let old = match fs::read(include) {
        Ok(bytes) => Some(bytes),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(format!("read include: {e}")),
    };
    let write = |bytes: &[u8]| -> Result<(), String> {
        let mut tmp = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
        tmp.write_all(bytes).and_then(|_| tmp.as_file().sync_all()).map_err(|e| e.to_string())?;
        tmp.persist(include).map_err(|e| e.to_string())?;
        Ok(())
    };
    write(format!("limit_rate {bytes_per_second};\n").as_bytes())?;
    let result = run("nginx", &["-t"]).and_then(|_| run("nginx", &["-s", "reload"]));
    if let Err(error) = result {
        let restore = match old {
            Some(bytes) => write(&bytes),
            None => fs::remove_file(include).map_err(|e| e.to_string()),
        };
        return Err(match restore {
            Ok(()) => format!("nginx validation or reload failed; file restored: {error}"),
            Err(e) => format!("nginx failed: {error}; restoring file failed: {e}"),
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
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
        assert!(apply_egress(&device, EgressLimit { rate_bps: 0, burst_bytes: 1 }, None).is_err());
        assert!(apply_nginx_rate(Path::new("/unused"), 0).is_err());
    }
}
