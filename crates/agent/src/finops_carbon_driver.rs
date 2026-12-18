#![forbid(unsafe_code)]

use chrono::Utc;
use fusionpanel_agent_protocol::v3v4::V3V4ExecutionResult;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const STANDARD_BIN_DIRS: &[&str] = &[
    "/usr/bin",
    "/usr/sbin",
    "/bin",
    "/sbin",
    "/usr/local/bin",
    "/usr/local/sbin",
];

const USER_HZ: f64 = 100.0;
const SECTOR_SIZE_BYTES: u64 = 512;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MemInfoSnapshot {
    pub total_kb: u64,
    pub free_kb: u64,
    pub available_kb: u64,
    pub used_kb: u64,
    pub utilization_pct: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LoadAvgSnapshot {
    pub load_1m: f64,
    pub load_5m: f64,
    pub load_15m: f64,
    pub runnable_entities: u64,
    pub total_entities: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RaplDomainReading {
    pub zone: String,
    pub name: String,
    pub energy_uj: u64,
    pub energy_joules: f64,
    pub max_energy_range_uj: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NetDevSample {
    pub interface: String,
    pub rx_bytes: u64,
    pub tx_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GpuInventoryEntry {
    pub index: u32,
    pub name: String,
    pub memory_total_mb: u64,
    pub memory_free_mb: u64,
    pub utilization_pct: f64,
}

/// Executes a Bloque 11 (`finops_carbon`) host driver action with capability gating and dry-run support.
pub fn execute_finops_carbon_action(
    action: &str,
    payload: &Value,
    dry_run: bool,
) -> Result<V3V4ExecutionResult, String> {
    let normalized = action.trim();
    if normalized.is_empty() {
        return Err("finops_carbon action must not be empty".to_string());
    }

    match normalized {
        "finops" | "finops_rightsize" | "rightsize" | "spot_preemption" => {
            execute_finops(payload, dry_run)
        }
        "aiops" | "aiops_heal" | "self_heal" | "anomaly_check" => execute_aiops(payload, dry_run),
        "carbon_aware" | "carbon" | "rapl_sample" | "carbon_window" => {
            execute_carbon_aware(payload, dry_run)
        }
        "capacity_market" | "capacity" | "capacity_snapshot" => {
            execute_capacity_market(payload, dry_run)
        }
        "billing_v2" | "billing" | "metering_sample" => execute_billing_v2(payload, dry_run),
        other => Err(format!("unsupported finops_carbon action: {other}")),
    }
}

fn execute_finops(payload: &Value, dry_run: bool) -> Result<V3V4ExecutionResult, String> {
    let meminfo_path = Path::new("/proc/meminfo");
    let loadavg_path = Path::new("/proc/loadavg");

    let mem = parse_proc_meminfo(meminfo_path)?;
    let load = parse_proc_loadavg(loadavg_path)?;
    let cpu_cores = available_cpu_cores();
    let cpu_load_pct = ((load.load_1m / cpu_cores as f64) * 100.0).clamp(0.0, 1000.0);

    let downsize_threshold = payload
        .get("downsize_threshold_pct")
        .and_then(Value::as_f64)
        .unwrap_or(25.0);
    let upsize_threshold = payload
        .get("upsize_threshold_pct")
        .and_then(Value::as_f64)
        .unwrap_or(85.0);

    let recommendation =
        if mem.utilization_pct < downsize_threshold && cpu_load_pct < downsize_threshold {
            "downsize"
        } else if mem.utilization_pct > upsize_threshold || cpu_load_pct > upsize_threshold {
            "upsize"
        } else {
            "optimal"
        };

    let notice_path = payload
        .get("spot_notice_path")
        .and_then(Value::as_str)
        .unwrap_or("/run/fp-spot-preemption-notice");
    let preemption_imminent = payload
        .get("preemption_imminent")
        .and_then(Value::as_bool)
        .unwrap_or_else(|| Path::new(notice_path).exists());

    let status = if dry_run { "dry_run" } else { "evaluated" };

    Ok(V3V4ExecutionResult {
        status: status.to_string(),
        applied: !dry_run,
        capability_available: true,
        details: json!({
            "module": "finops",
            "cpu_cores": cpu_cores,
            "cpu_load_pct": round2(cpu_load_pct),
            "memory": mem,
            "loadavg": load,
            "rightsizing": {
                "recommendation": recommendation,
                "downsize_threshold_pct": downsize_threshold,
                "upsize_threshold_pct": upsize_threshold,
            },
            "spot_preemption": {
                "preemption_imminent": preemption_imminent,
                "notice_path": notice_path,
            }
        }),
        logs: vec![format!(
            "finops evaluated: recommendation={recommendation}, mem_util={}%, cpu_load={}%, preemption_imminent={preemption_imminent}",
            round2(mem.utilization_pct),
            round2(cpu_load_pct)
        )],
    })
}

fn execute_aiops(payload: &Value, dry_run: bool) -> Result<V3V4ExecutionResult, String> {
    let service = payload
        .get("service")
        .and_then(Value::as_str)
        .unwrap_or("nginx");
    validate_systemd_unit_name(service)?;

    let mem = parse_proc_meminfo(Path::new("/proc/meminfo"))?;
    let load = parse_proc_loadavg(Path::new("/proc/loadavg"))?;
    let cpu_cores = available_cpu_cores();
    let default_cpu_pct = ((load.load_1m / cpu_cores as f64) * 100.0).clamp(0.0, 1000.0);

    let observed_cpu_pct = payload
        .get("observed_cpu_pct")
        .and_then(Value::as_f64)
        .unwrap_or(default_cpu_pct);
    let observed_mem_pct = payload
        .get("observed_mem_pct")
        .and_then(Value::as_f64)
        .unwrap_or(mem.utilization_pct);

    let cpu_threshold_pct = payload
        .get("cpu_threshold_pct")
        .and_then(Value::as_f64)
        .unwrap_or(90.0);
    let mem_threshold_pct = payload
        .get("mem_threshold_pct")
        .and_then(Value::as_f64)
        .unwrap_or(90.0);

    let cpu_breach = observed_cpu_pct > cpu_threshold_pct;
    let mem_breach = observed_mem_pct > mem_threshold_pct;
    let anomaly_detected = cpu_breach || mem_breach;

    let systemctl_bin = find_binary("systemctl");
    let capability_available = systemctl_bin.is_some();

    let service_state = match &systemctl_bin {
        Some(bin) => query_systemctl_is_active(bin, service),
        None => "unavailable".to_string(),
    };

    let auto_heal = payload
        .get("auto_heal")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let execute_restart = payload
        .get("execute_restart")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let needs_heal = anomaly_detected || (auto_heal && service_state != "active");

    let mut logs = vec![format!(
        "aiops evaluated: service={service}, state={service_state}, anomaly_detected={anomaly_detected}"
    )];

    let mut applied = false;
    let status = if dry_run {
        if needs_heal {
            logs.push(format!(
                "dry_run: staged self-heal spec `systemctl restart {service}`"
            ));
        }
        "dry_run"
    } else if needs_heal && execute_restart {
        if let Some(bin) = &systemctl_bin {
            match Command::new(bin).args(["restart", service]).output() {
                Ok(out) if out.status.success() => {
                    applied = true;
                    logs.push(format!("executed `systemctl restart {service}`"));
                    "healed"
                }
                Ok(out) => {
                    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
                    logs.push(format!(
                        "self-heal restart failed for {service}: exit={:?}, stderr={stderr}",
                        out.status.code()
                    ));
                    "heal_failed"
                }
                Err(err) => {
                    logs.push(format!("self-heal spawn error for {service}: {err}"));
                    "heal_failed"
                }
            }
        } else {
            logs.push("systemctl binary unavailable; self-heal staged only".to_string());
            "capability_unavailable"
        }
    } else {
        "evaluated"
    };

    Ok(V3V4ExecutionResult {
        status: status.to_string(),
        applied,
        capability_available,
        details: json!({
            "module": "aiops",
            "service": service,
            "service_state": service_state,
            "systemctl_path": systemctl_bin,
            "anomaly": {
                "detected": anomaly_detected,
                "cpu_breach": cpu_breach,
                "mem_breach": mem_breach,
                "observed_cpu_pct": round2(observed_cpu_pct),
                "observed_mem_pct": round2(observed_mem_pct),
                "cpu_threshold_pct": cpu_threshold_pct,
                "mem_threshold_pct": mem_threshold_pct,
            },
            "restart_spec": {
                "command": "systemctl",
                "args": ["restart", service],
                "needs_heal": needs_heal,
            }
        }),
        logs,
    })
}

fn execute_carbon_aware(payload: &Value, dry_run: bool) -> Result<V3V4ExecutionResult, String> {
    let rapl_root = Path::new("/sys/class/powercap/intel-rapl");
    let readings = read_intel_rapl_counters(rapl_root);
    let rapl_available = !readings.is_empty();

    let total_energy_uj: u64 = readings.iter().map(|r| r.energy_uj).sum();
    let total_energy_joules = total_energy_uj as f64 / 1_000_000.0;

    let current_intensity = payload
        .get("current_intensity_gco2_kwh")
        .and_then(Value::as_f64)
        .unwrap_or(250.0);
    let max_intensity = payload
        .get("max_intensity_gco2_kwh")
        .and_then(Value::as_f64)
        .unwrap_or(300.0);
    let defer_window_minutes = payload
        .get("defer_window_minutes")
        .and_then(Value::as_u64)
        .unwrap_or(60);

    let within_green_window = current_intensity <= max_intensity;
    let schedule_decision = if within_green_window {
        "run_now"
    } else {
        "defer"
    };

    let mut logs = Vec::new();
    if rapl_available {
        logs.push(format!(
            "intel-rapl sampled {} zone(s), total_energy_joules={}",
            readings.len(),
            round2(total_energy_joules)
        ));
    } else {
        logs.push("intel-rapl counters unavailable; using graceful fallback".to_string());
    }
    logs.push(format!(
        "carbon_window check: intensity={current_intensity} gCO2/kWh (max={max_intensity}), decision={schedule_decision}"
    ));

    let status = if dry_run { "dry_run" } else { "sampled" };

    Ok(V3V4ExecutionResult {
        status: status.to_string(),
        applied: !dry_run && within_green_window,
        capability_available: rapl_available,
        details: json!({
            "module": "carbon_aware",
            "rapl_available": rapl_available,
            "rapl_zones": readings,
            "total_energy_uj": total_energy_uj,
            "total_energy_joules": round2(total_energy_joules),
            "carbon_window": {
                "current_intensity_gco2_kwh": current_intensity,
                "max_intensity_gco2_kwh": max_intensity,
                "within_green_window": within_green_window,
                "decision": schedule_decision,
                "defer_window_minutes": defer_window_minutes,
            }
        }),
        logs,
    })
}

fn execute_capacity_market(payload: &Value, dry_run: bool) -> Result<V3V4ExecutionResult, String> {
    let mem = parse_proc_meminfo(Path::new("/proc/meminfo"))?;
    let load = parse_proc_loadavg(Path::new("/proc/loadavg"))?;
    let cpu_cores = available_cpu_cores();
    let free_cpu_cores = (cpu_cores as f64 - load.load_1m).max(0.0);

    let nvidia_smi = find_binary("nvidia-smi");
    let gpus = match &nvidia_smi {
        Some(bin) => probe_nvidia_gpus(bin),
        None => Vec::new(),
    };
    let free_gpu_memory_mb: u64 = gpus.iter().map(|g| g.memory_free_mb).sum();
    let listing_region = payload
        .get("region")
        .and_then(Value::as_str)
        .unwrap_or("eu-central");

    let status = if dry_run { "dry_run" } else { "ready" };

    Ok(V3V4ExecutionResult {
        status: status.to_string(),
        applied: !dry_run,
        capability_available: true,
        details: json!({
            "module": "capacity_market",
            "region": listing_region,
            "cpu": {
                "total_cores": cpu_cores,
                "free_cores_estimate": round2(free_cpu_cores),
                "load_1m": load.load_1m,
            },
            "memory": {
                "total_mb": mem.total_kb / 1024,
                "available_mb": mem.available_kb / 1024,
                "free_mb": mem.free_kb / 1024,
            },
            "gpu": {
                "nvidia_smi_available": nvidia_smi.is_some(),
                "gpu_count": gpus.len(),
                "free_gpu_memory_mb": free_gpu_memory_mb,
                "devices": gpus,
            }
        }),
        logs: vec![format!(
            "capacity_market snapshot: cpu_free={} cores, ram_avail={} MB, gpus={}",
            round2(free_cpu_cores),
            mem.available_kb / 1024,
            gpus.len()
        )],
    })
}

fn execute_billing_v2(payload: &Value, dry_run: bool) -> Result<V3V4ExecutionResult, String> {
    let cpu_seconds = parse_proc_stat_cpu_seconds(Path::new("/proc/stat"))?;
    let (disk_read_bytes, disk_write_bytes) =
        parse_proc_diskstats_bytes(Path::new("/proc/diskstats"))?;
    let net_samples = parse_proc_net_dev(Path::new("/proc/net/dev"))?;

    let include_loopback = payload
        .get("include_loopback")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    let (rx_bytes, tx_bytes): (u64, u64) = net_samples
        .iter()
        .filter(|s| include_loopback || s.interface != "lo")
        .fold((0, 0), |(rx, tx), s| (rx + s.rx_bytes, tx + s.tx_bytes));

    let status = if dry_run { "dry_run" } else { "sampled" };

    Ok(V3V4ExecutionResult {
        status: status.to_string(),
        applied: !dry_run,
        capability_available: true,
        details: json!({
            "module": "billing_v2",
            "sampled_at": Utc::now().to_rfc3339(),
            "cpu_seconds": round2(cpu_seconds),
            "disk_read_bytes": disk_read_bytes,
            "disk_write_bytes": disk_write_bytes,
            "disk_total_bytes": disk_read_bytes.saturating_add(disk_write_bytes),
            "network_rx_bytes": rx_bytes,
            "network_tx_bytes": tx_bytes,
            "interfaces": net_samples,
        }),
        logs: vec![format!(
            "billing_v2 sampled: cpu_seconds={}, disk_bytes={}, net_rx={}, net_tx={}",
            round2(cpu_seconds),
            disk_read_bytes.saturating_add(disk_write_bytes),
            rx_bytes,
            tx_bytes
        )],
    })
}

pub fn parse_proc_meminfo(path: &Path) -> Result<MemInfoSnapshot, String> {
    let raw = fs::read_to_string(path)
        .map_err(|err| format!("failed to read {}: {err}", path.display()))?;

    let mut total_kb = 0_u64;
    let mut free_kb = 0_u64;
    let mut available_kb = 0_u64;
    let mut buffers_kb = 0_u64;
    let mut cached_kb = 0_u64;

    for line in raw.lines() {
        if line.starts_with("MemTotal:") {
            total_kb = parse_meminfo_kb(line);
        } else if line.starts_with("MemFree:") {
            free_kb = parse_meminfo_kb(line);
        } else if line.starts_with("MemAvailable:") {
            available_kb = parse_meminfo_kb(line);
        } else if line.starts_with("Buffers:") {
            buffers_kb = parse_meminfo_kb(line);
        } else if line.starts_with("Cached:") {
            cached_kb = parse_meminfo_kb(line);
        }
    }

    if total_kb == 0 {
        return Err(format!("invalid meminfo in {}: MemTotal=0", path.display()));
    }

    if available_kb == 0 {
        available_kb = free_kb.saturating_add(buffers_kb).saturating_add(cached_kb);
    }

    let used_kb = total_kb.saturating_sub(available_kb);
    let utilization_pct = ((used_kb as f64 / total_kb as f64) * 100.0).clamp(0.0, 100.0);

    Ok(MemInfoSnapshot {
        total_kb,
        free_kb,
        available_kb,
        used_kb,
        utilization_pct,
    })
}

fn parse_meminfo_kb(line: &str) -> u64 {
    line.split_whitespace()
        .nth(1)
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(0)
}

pub fn parse_proc_loadavg(path: &Path) -> Result<LoadAvgSnapshot, String> {
    let raw = fs::read_to_string(path)
        .map_err(|err| format!("failed to read {}: {err}", path.display()))?;
    let parts: Vec<&str> = raw.split_whitespace().collect();
    if parts.len() < 4 {
        return Err(format!("malformed loadavg in {}", path.display()));
    }

    let load_1m = parts[0]
        .parse::<f64>()
        .map_err(|e| format!("invalid load_1m: {e}"))?;
    let load_5m = parts[1]
        .parse::<f64>()
        .map_err(|e| format!("invalid load_5m: {e}"))?;
    let load_15m = parts[2]
        .parse::<f64>()
        .map_err(|e| format!("invalid load_15m: {e}"))?;

    let (runnable_entities, total_entities) = match parts[3].split_once('/') {
        Some((r, t)) => (r.parse::<u64>().unwrap_or(0), t.parse::<u64>().unwrap_or(0)),
        None => (0, 0),
    };

    Ok(LoadAvgSnapshot {
        load_1m,
        load_5m,
        load_15m,
        runnable_entities,
        total_entities,
    })
}

pub fn read_intel_rapl_counters(root: &Path) -> Vec<RaplDomainReading> {
    let Ok(entries) = fs::read_dir(root) else {
        return Vec::new();
    };

    let mut readings = Vec::new();
    for entry in entries.flatten() {
        let zone_path = entry.path();
        if !zone_path.is_dir() {
            continue;
        }
        let zone = entry.file_name().to_string_lossy().to_string();
        if !zone.starts_with("intel-rapl:") {
            continue;
        }

        let energy_path = zone_path.join("energy_uj");
        let Ok(energy_raw) = fs::read_to_string(&energy_path) else {
            continue;
        };
        let Ok(energy_uj) = energy_raw.trim().parse::<u64>() else {
            continue;
        };

        let name = fs::read_to_string(zone_path.join("name"))
            .map(|s| s.trim().to_string())
            .unwrap_or_else(|_| zone.clone());
        let max_energy_range_uj = fs::read_to_string(zone_path.join("max_energy_range_uj"))
            .ok()
            .and_then(|s| s.trim().parse::<u64>().ok());

        readings.push(RaplDomainReading {
            zone,
            name,
            energy_uj,
            energy_joules: energy_uj as f64 / 1_000_000.0,
            max_energy_range_uj,
        });
    }

    readings.sort_by(|a, b| a.zone.cmp(&b.zone));
    readings
}

pub fn parse_proc_stat_cpu_seconds(path: &Path) -> Result<f64, String> {
    let raw = fs::read_to_string(path)
        .map_err(|err| format!("failed to read {}: {err}", path.display()))?;

    for line in raw.lines() {
        if line.starts_with("cpu ") {
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() >= 5 {
                let user: u64 = parts[1].parse().unwrap_or(0);
                let nice: u64 = parts[2].parse().unwrap_or(0);
                let system: u64 = parts[3].parse().unwrap_or(0);
                let irq: u64 = parts.get(6).and_then(|v| v.parse().ok()).unwrap_or(0);
                let softirq: u64 = parts.get(7).and_then(|v| v.parse().ok()).unwrap_or(0);
                let steal: u64 = parts.get(8).and_then(|v| v.parse().ok()).unwrap_or(0);
                let active_jiffies = user + nice + system + irq + softirq + steal;
                return Ok(active_jiffies as f64 / USER_HZ);
            }
        }
    }

    Err(format!("missing aggregate cpu line in {}", path.display()))
}

pub fn parse_proc_diskstats_bytes(path: &Path) -> Result<(u64, u64), String> {
    let raw = fs::read_to_string(path)
        .map_err(|err| format!("failed to read {}: {err}", path.display()))?;

    let mut read_sectors = 0_u64;
    let mut write_sectors = 0_u64;

    for line in raw.lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() >= 10 {
            let dev_name = parts[2];
            if dev_name.starts_with("loop") || dev_name.starts_with("ram") {
                continue;
            }
            let r_sec: u64 = parts[5].parse().unwrap_or(0);
            let w_sec: u64 = parts[9].parse().unwrap_or(0);
            read_sectors = read_sectors.saturating_add(r_sec);
            write_sectors = write_sectors.saturating_add(w_sec);
        }
    }

    Ok((
        read_sectors.saturating_mul(SECTOR_SIZE_BYTES),
        write_sectors.saturating_mul(SECTOR_SIZE_BYTES),
    ))
}

pub fn parse_proc_net_dev(path: &Path) -> Result<Vec<NetDevSample>, String> {
    let raw = fs::read_to_string(path)
        .map_err(|err| format!("failed to read {}: {err}", path.display()))?;

    let mut samples = Vec::new();
    for line in raw.lines().skip(2) {
        let Some((iface_part, metrics_part)) = line.split_once(':') else {
            continue;
        };
        let interface = iface_part.trim();
        if interface.is_empty() {
            continue;
        }
        let cols: Vec<&str> = metrics_part.split_whitespace().collect();
        if cols.len() < 9 {
            continue;
        }
        let rx_bytes: u64 = cols[0].parse().unwrap_or(0);
        let tx_bytes: u64 = cols[8].parse().unwrap_or(0);
        samples.push(NetDevSample {
            interface: interface.to_string(),
            rx_bytes,
            tx_bytes,
        });
    }

    Ok(samples)
}

pub fn validate_systemd_unit_name(name: &str) -> Result<(), String> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.len() > 128 {
        return Err("service name must be 1..=128 characters".to_string());
    }
    if !trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '@'))
    {
        return Err(format!("invalid systemd unit name: {trimmed}"));
    }
    Ok(())
}

fn available_cpu_cores() -> usize {
    std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1)
}

fn find_binary(name: &str) -> Option<String> {
    let mut dirs = Vec::new();
    let mut seen = HashSet::new();

    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            if seen.insert(dir.clone()) {
                dirs.push(dir);
            }
        }
    }

    for standard in STANDARD_BIN_DIRS {
        let dir = PathBuf::from(standard);
        if seen.insert(dir.clone()) {
            dirs.push(dir);
        }
    }

    for dir in dirs {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Some(candidate.display().to_string());
        }
    }
    None
}

fn query_systemctl_is_active(bin: &str, service: &str) -> String {
    match Command::new(bin).args(["is-active", service]).output() {
        Ok(out) => {
            let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if stdout.is_empty() {
                "unknown".to_string()
            } else {
                stdout
            }
        }
        Err(_) => "unavailable".to_string(),
    }
}

fn probe_nvidia_gpus(bin: &str) -> Vec<GpuInventoryEntry> {
    let Ok(out) = Command::new(bin)
        .args([
            "--query-gpu=index,name,memory.total,memory.free,utilization.gpu",
            "--format=csv,noheader,nounits",
        ])
        .output()
    else {
        return Vec::new();
    };

    if !out.status.success() {
        return Vec::new();
    }

    let text = String::from_utf8_lossy(&out.stdout);
    parse_nvidia_smi_csv(&text)
}

fn parse_nvidia_smi_csv(csv: &str) -> Vec<GpuInventoryEntry> {
    let mut entries = Vec::new();
    for line in csv.lines() {
        let cols: Vec<&str> = line.split(',').map(str::trim).collect();
        if cols.len() < 5 {
            continue;
        }
        let Ok(index) = cols[0].parse::<u32>() else {
            continue;
        };
        let memory_total_mb = cols[2].parse::<u64>().unwrap_or(0);
        let memory_free_mb = cols[3].parse::<u64>().unwrap_or(0);
        let utilization_pct = cols[4].parse::<f64>().unwrap_or(0.0);
        entries.push(GpuInventoryEntry {
            index,
            name: cols[1].to_string(),
            memory_total_mb,
            memory_free_mb,
            utilization_pct,
        });
    }
    entries
}

fn round2(val: f64) -> f64 {
    (val * 100.0).round() / 100.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn finops_parses_proc_meminfo_and_loadavg_and_evaluates_rightsizing() {
        let dir = TempDir::new().expect("tempdir");
        let mem_path = dir.path().join("meminfo");
        let load_path = dir.path().join("loadavg");

        fs::write(
            &mem_path,
            "MemTotal:       16384000 kB\nMemFree:         4000000 kB\nMemAvailable:   12288000 kB\nBuffers:          200000 kB\nCached:          1000000 kB\n",
        )
        .expect("write meminfo");
        fs::write(&load_path, "0.42 0.35 0.28 2/412 19843\n").expect("write loadavg");

        let mem = parse_proc_meminfo(&mem_path).expect("parse meminfo");
        assert_eq!(mem.total_kb, 16_384_000);
        assert_eq!(mem.available_kb, 12_288_000);
        assert_eq!(mem.used_kb, 4_096_000);
        assert!((mem.utilization_pct - 25.0).abs() < 0.01);

        let load = parse_proc_loadavg(&load_path).expect("parse loadavg");
        assert!((load.load_1m - 0.42).abs() < 0.001);
        assert_eq!(load.runnable_entities, 2);
        assert_eq!(load.total_entities, 412);

        let res =
            execute_finops_carbon_action("finops", &json!({ "preemption_imminent": true }), true)
                .expect("execute finops");
        assert_eq!(res.status, "dry_run");
        assert!(!res.applied);
        assert!(res.capability_available);
        assert_eq!(res.details["module"], "finops");
        assert_eq!(res.details["spot_preemption"]["preemption_imminent"], true);
    }

    #[test]
    fn aiops_evaluates_thresholds_and_stages_dry_run_heal() {
        let res = execute_finops_carbon_action(
            "aiops",
            &json!({
                "service": "fusionpanel-worker",
                "observed_cpu_pct": 95.5,
                "cpu_threshold_pct": 90.0
            }),
            true,
        )
        .expect("execute aiops");

        assert_eq!(res.status, "dry_run");
        assert!(!res.applied);
        assert_eq!(res.details["module"], "aiops");
        assert_eq!(res.details["anomaly"]["detected"], true);
        assert_eq!(res.details["anomaly"]["cpu_breach"], true);
        assert_eq!(res.details["restart_spec"]["needs_heal"], true);
        assert_eq!(
            res.details["restart_spec"]["args"],
            json!(["restart", "fusionpanel-worker"])
        );
    }

    #[test]
    fn carbon_aware_parses_intel_rapl_and_falls_back_gracefully() {
        let dir = TempDir::new().expect("tempdir");
        let pkg0 = dir.path().join("intel-rapl:0");
        fs::create_dir_all(&pkg0).expect("create rapl zone");
        fs::write(pkg0.join("name"), "package-0\n").expect("write name");
        fs::write(pkg0.join("energy_uj"), "2500000\n").expect("write energy_uj");
        fs::write(pkg0.join("max_energy_range_uj"), "262143328850\n").expect("write max");

        let readings = read_intel_rapl_counters(dir.path());
        assert_eq!(readings.len(), 1);
        assert_eq!(readings[0].name, "package-0");
        assert_eq!(readings[0].energy_uj, 2_500_000);
        assert!((readings[0].energy_joules - 2.5).abs() < 0.001);

        let missing = read_intel_rapl_counters(&dir.path().join("nonexistent"));
        assert!(missing.is_empty());

        let res = execute_finops_carbon_action(
            "carbon_aware",
            &json!({
                "current_intensity_gco2_kwh": 420.0,
                "max_intensity_gco2_kwh": 300.0
            }),
            false,
        )
        .expect("execute carbon_aware");
        assert_eq!(res.status, "sampled");
        assert!(!res.applied);
        assert_eq!(res.details["carbon_window"]["decision"], "defer");
    }

    #[test]
    fn capacity_market_returns_inventory_and_parses_nvidia_csv() {
        let parsed = parse_nvidia_smi_csv(
            "0, NVIDIA L4, 23034, 20480, 12\n1, NVIDIA L4, 23034, 18000, 35\n",
        );
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].name, "NVIDIA L4");
        assert_eq!(parsed[0].memory_free_mb, 20480);

        let res = execute_finops_carbon_action(
            "capacity_market",
            &json!({ "region": "de-fra-1" }),
            false,
        )
        .expect("execute capacity_market");
        assert_eq!(res.status, "ready");
        assert!(res.applied);
        assert!(res.capability_available);
        assert_eq!(res.details["module"], "capacity_market");
        assert_eq!(res.details["region"], "de-fra-1");
        assert!(res.details["cpu"]["total_cores"].as_u64().unwrap_or(0) >= 1);
    }

    #[test]
    fn billing_v2_parses_proc_stat_diskstats_and_net_dev() {
        let dir = TempDir::new().expect("tempdir");
        let stat_path = dir.path().join("stat");
        let disk_path = dir.path().join("diskstats");
        let net_path = dir.path().join("net_dev");

        fs::write(&stat_path, "cpu  1000 200 300 5000 100 50 50 0 0 0\n").expect("write stat");
        fs::write(
            &disk_path,
            "   7       0 loop0 10 0 100 0 0 0 0 0 0 0 0\n   8       0 sda 100 0 2000 0 50 0 1000 0 0 0 0\n",
        )
        .expect("write diskstats");
        fs::write(
            &net_path,
            "Inter-|   Receive                                                |  Transmit\n face |bytes    packets errs drop fifo frame compressed multicast|bytes    packets errs drop fifo colls carrier compressed\n    lo: 1000 10 0 0 0 0 0 0 1000 10 0 0 0 0 0 0\n  eth0: 50000 500 0 0 0 0 0 0 25000 250 0 0 0 0 0 0\n",
        )
        .expect("write net_dev");

        let cpu_s = parse_proc_stat_cpu_seconds(&stat_path).expect("parse stat");
        assert!((cpu_s - 16.0).abs() < 0.001);

        let (r_bytes, w_bytes) = parse_proc_diskstats_bytes(&disk_path).expect("parse diskstats");
        assert_eq!(r_bytes, 2000 * 512);
        assert_eq!(w_bytes, 1000 * 512);

        let net = parse_proc_net_dev(&net_path).expect("parse net_dev");
        assert_eq!(net.len(), 2);
        assert_eq!(net[1].interface, "eth0");
        assert_eq!(net[1].rx_bytes, 50000);
        assert_eq!(net[1].tx_bytes, 25000);

        let res = execute_finops_carbon_action("billing_v2", &json!({}), false)
            .expect("execute billing_v2");
        assert_eq!(res.status, "sampled");
        assert!(res.applied);
        assert_eq!(res.details["module"], "billing_v2");
    }

    #[test]
    fn rejects_unknown_actions_and_invalid_service_names() {
        let err_empty = execute_finops_carbon_action("", &json!({}), true)
            .expect_err("empty action should fail");
        assert!(err_empty.contains("must not be empty"));

        let err_unknown = execute_finops_carbon_action("unknown_action", &json!({}), true)
            .expect_err("unknown action should fail");
        assert!(err_unknown.contains("unsupported finops_carbon action"));

        let err_svc =
            execute_finops_carbon_action("aiops", &json!({ "service": "nginx; rm -rf /" }), true)
                .expect_err("invalid unit name should fail");
        assert!(err_svc.contains("invalid systemd unit name"));
    }
}
