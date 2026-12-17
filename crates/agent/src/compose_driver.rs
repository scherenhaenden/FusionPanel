#![forbid(unsafe_code)]

//! Executes only the validated, generated Compose subset. No user YAML reaches
//! the engine. Existing resources must carry this node, tenant and stack's labels.

use crate::container_driver::{DockerRunner, SystemDockerRunner};
use fusionpanel_agent_protocol::compose_v1::{ComposeAction, ComposePayload};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use tokio::sync::Mutex;
use uuid::Uuid;

static COMPOSE_LOCK: Mutex<()> = Mutex::const_new(());
const MANAGED: &str = "fusionpanel.compose.managed";
const NODE: &str = "fusionpanel.compose.node";
const TENANT: &str = "fusionpanel.compose.tenant";
const STACK: &str = "fusionpanel.compose.stack";
const SPEC: &str = "fusionpanel.compose.spec";

#[derive(Debug)]
struct Observed {
    services: BTreeMap<String, bool>,
    network: bool,
    healthy: bool,
    volumes: BTreeSet<String>,
}

fn project(p: &ComposePayload) -> String {
    format!("fp-{}-{}", p.tenant_id.simple(), p.stack_id.simple())
}

fn labels(p: &ComposePayload) -> BTreeMap<String, String> {
    let spec = serde_json::to_vec(&p.services).expect("serializable compose services");
    BTreeMap::from([
        (MANAGED.into(), "true".into()),
        (NODE.into(), p.node_id.to_string()),
        (TENANT.into(), p.tenant_id.to_string()),
        (STACK.into(), p.stack_id.to_string()),
        (SPEC.into(), hex::encode(Sha256::digest(spec))),
    ])
}

fn owned(value: &Value, expected: &BTreeMap<String, String>) -> bool {
    expected
        .iter()
        .all(|(key, val)| value.get(key).and_then(Value::as_str) == Some(val.as_str()))
}

fn definition(p: &ComposePayload) -> Value {
    let owner = labels(p);
    let mut services = serde_json::Map::new();
    for (name, svc) in &p.services {
        let ports: Vec<_> = svc
            .ports
            .iter()
            .map(|port| {
                json!({
                    "target": port.target, "published": port.published.to_string(),
                    "host_ip": "127.0.0.1", "protocol": "tcp"
                })
            })
            .collect();
        let mounts: Vec<_> = svc.mounts.iter().map(|m| json!({
            "type": "volume", "source": m.source, "target": m.target, "read_only": m.read_only
        })).collect();
        let mut service = json!({
            "image": svc.image, "ports": ports, "labels": owner,
            "read_only": true, "cap_drop": ["ALL"],
            "security_opt": ["no-new-privileges:true"], "user": "65534:65534",
            "mem_limit": "256m", "cpus": 0.5, "pids_limit": 128
        });
        if !mounts.is_empty() {
            service["volumes"] = json!(mounts);
        }
        services.insert(name.clone(), service);
    }
    let volumes: BTreeMap<_, _> = p
        .volume_names()
        .into_iter()
        .map(|name| (name, json!({"labels": owner})))
        .collect();
    json!({"services": services, "networks": {"default": {"labels": owner}}, "volumes": volumes})
}

async fn run(runner: &dyn DockerRunner, args: Vec<String>) -> Result<String, String> {
    let out = runner
        .run(&args)
        .await
        .map_err(|_| "Container engine unavailable or timed out".to_string())?;
    if !out.success || out.stdout.len() > 1024 * 1024 {
        return Err("Container engine command failed".into());
    }
    Ok(out.stdout)
}

async fn ids(runner: &dyn DockerRunner, args: Vec<String>) -> Result<Vec<String>, String> {
    let output = run(runner, args).await?;
    let ids: Vec<_> = output.split_whitespace().map(str::to_owned).collect();
    if ids.len() > 16
        || ids
            .iter()
            .any(|id| id.len() < 12 || id.len() > 64 || !id.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        return Err("Unexpected container engine resource list".into());
    }
    Ok(ids)
}

async fn inspect(runner: &dyn DockerRunner, kind: &str, id: &str) -> Result<Value, String> {
    let output = run(runner, vec![kind.into(), "inspect".into(), id.into()]).await?;
    let values: Vec<Value> =
        serde_json::from_str(&output).map_err(|_| "Invalid engine inspection".to_string())?;
    if values.len() != 1 {
        return Err("Invalid engine inspection".into());
    }
    Ok(values.into_iter().next().unwrap())
}

async fn observe(runner: &dyn DockerRunner, p: &ComposePayload) -> Result<Observed, String> {
    let project = project(p);
    let filter = format!("label=com.docker.compose.project={project}");
    let containers = ids(
        runner,
        vec![
            "ps".into(),
            "-a".into(),
            "-q".into(),
            "--filter".into(),
            filter.clone(),
        ],
    )
    .await?;
    let networks = ids(
        runner,
        vec![
            "network".into(),
            "ls".into(),
            "-q".into(),
            "--filter".into(),
            filter.clone(),
        ],
    )
    .await?;
    let volumes = run(
        runner,
        vec![
            "volume".into(),
            "ls".into(),
            "-q".into(),
            "--filter".into(),
            filter,
        ],
    )
    .await?;
    if networks.len() > 1 {
        return Err("Unexpected Compose resources require reconciliation".into());
    }
    let expected = labels(p);
    let allowed_volumes: BTreeSet<_> = p
        .volume_names()
        .into_iter()
        .map(|name| format!("{project}_{name}"))
        .collect();
    let mut owned_volumes = BTreeSet::new();
    for name in volumes.split_whitespace() {
        if !allowed_volumes.contains(name) || !owned_volumes.insert(name.to_string()) {
            return Err("Unexpected Compose volume requires reconciliation".into());
        }
        let v = inspect(runner, "volume", name).await?;
        if v["Name"].as_str() != Some(name) || !owned(&v["Labels"], &expected) {
            return Err("Compose volume ownership mismatch".into());
        }
    }
    if !allowed_volumes.is_empty() {
        let names = run(
            runner,
            vec![
                "volume".into(),
                "ls".into(),
                "--format".into(),
                "{{.Name}}".into(),
            ],
        )
        .await?;
        if names
            .lines()
            .any(|name| allowed_volumes.contains(name) && !owned_volumes.contains(name))
        {
            return Err("Foreign Compose volume name collision".into());
        }
    }
    let mut services = BTreeMap::new();
    let mut healthy = true;
    for id in containers {
        let v = inspect(runner, "container", &id).await?;
        let l = &v["Config"]["Labels"];
        let name = l
            .get("com.docker.compose.service")
            .and_then(Value::as_str)
            .ok_or("Missing service ownership")?;
        let svc = p.services.get(name).ok_or("Unexpected Compose service")?;
        if !owned(l, &expected)
            || v["Config"]["Image"].as_str() != Some(svc.image.as_str())
            || services.contains_key(name)
        {
            return Err("Compose container ownership or specification mismatch".into());
        }
        let mounts = v["Mounts"]
            .as_array()
            .ok_or("Missing container mount inspection")?;
        if mounts.len() != svc.mounts.len() {
            return Err("Unexpected container mounts".into());
        }
        for mount in &svc.mounts {
            let volume = format!("{project}_{}", mount.source);
            if !owned_volumes.contains(&volume)
                || !mounts.iter().any(|m| {
                    m["Type"].as_str() == Some("volume")
                        && m["Name"].as_str() == Some(volume.as_str())
                        && m["Destination"].as_str() == Some(mount.target.as_str())
                        && m["RW"].as_bool() == Some(!mount.read_only)
                })
            {
                return Err("Compose mount specification mismatch".into());
            }
        }
        let running = v["State"]["Running"]
            .as_bool()
            .ok_or("Missing container state")?;
        if running
            && matches!(
                v["State"]["Health"]["Status"].as_str(),
                Some("unhealthy" | "starting")
            )
        {
            healthy = false;
        }
        services.insert(name.to_string(), running);
    }
    for id in &networks {
        let v = inspect(runner, "network", id).await?;
        if !owned(&v["Labels"], &expected)
            || v["Name"].as_str() != Some(&format!("{project}_default"))
        {
            return Err("Compose network ownership mismatch".into());
        }
    }
    if networks.is_empty() {
        let names = run(
            runner,
            vec![
                "network".into(),
                "ls".into(),
                "--format".into(),
                "{{.Name}}".into(),
            ],
        )
        .await?;
        if names
            .lines()
            .any(|name| name == format!("{project}_default"))
        {
            return Err("Foreign Compose network name collision".into());
        }
    }
    Ok(Observed {
        services,
        network: !networks.is_empty(),
        healthy,
        volumes: owned_volumes,
    })
}

async fn compose(
    runner: &dyn DockerRunner,
    p: &ComposePayload,
    file: &std::path::Path,
    command: &[&str],
) -> Result<(), String> {
    let mut args = vec![
        "compose".into(),
        "--project-name".into(),
        project(p),
        "--file".into(),
        file.to_str().ok_or("Invalid temporary path")?.to_owned(),
    ];
    args.extend(command.iter().map(|s| s.to_string()));
    run(runner, args).await.map(|_| ())
}

pub async fn execute(node_id: &str, p: &ComposePayload) -> Result<String, String> {
    let node = Uuid::parse_str(node_id).map_err(|_| "Invalid node identity")?;
    p.validate().map_err(|_| "Invalid Compose request")?;
    if p.node_id != node {
        return Err("Compose request targets a different node".into());
    }
    let _guard = COMPOSE_LOCK.lock().await;
    execute_with_runner(&SystemDockerRunner, p).await
}

async fn execute_with_runner(
    runner: &dyn DockerRunner,
    p: &ComposePayload,
) -> Result<String, String> {
    let dir = tempfile::tempdir().map_err(|_| "Cannot create private Compose directory")?;
    let file = dir.path().join("compose.json");
    std::fs::write(
        &file,
        serde_json::to_vec(&definition(p)).map_err(|_| "Cannot render Compose")?,
    )
    .map_err(|_| "Cannot write Compose configuration")?;
    let before = observe(runner, p).await?;
    let empty = before.services.is_empty() && !before.network;
    let complete = before.services.len() == p.services.len()
        && before.network
        && before.volumes.len() == p.volume_names().len();
    match p.action {
        ComposeAction::Deploy => {
            if !empty && !complete {
                return Err("Partial Compose state requires reconciliation".into());
            }
            if complete {
                if before.services.values().all(|v| *v) && before.healthy {
                    return Ok("Compose stack already running".into());
                }
                if before.services.values().any(|v| *v) {
                    return Err("Mixed Compose state requires reconciliation".into());
                }
                compose(runner, p, &file, &["start"]).await?;
            } else {
                for service in p.services.values() {
                    let image = inspect(runner, "image", &service.image).await?;
                    if image["Config"]["Volumes"]
                        .as_object()
                        .is_some_and(|v| !v.is_empty())
                    {
                        return Err("Images declaring volumes are unsupported".into());
                    }
                }
                let result = compose(
                    runner,
                    p,
                    &file,
                    &["up", "--detach", "--no-build", "--pull", "never"],
                )
                .await;
                if result.is_err() {
                    rollback_new(runner, p, &file).await?;
                    return Err(
                        "Compose deployment failed; containers rolled back and volumes preserved"
                            .into(),
                    );
                }
            }
            let after = observe(runner, p).await;
            if !matches!(&after, Ok(o) if o.network && o.healthy && o.services.len() == p.services.len() && o.services.values().all(|v| *v))
            {
                if empty {
                    rollback_new(runner, p, &file).await?;
                } else {
                    compose(runner, p, &file, &["stop"])
                        .await
                        .map_err(|_| "Compose reconciliation required")?;
                }
                return Err("Compose deployment verification failed".into());
            }
            Ok("Compose stack running".into())
        }
        ComposeAction::Stop => {
            if !complete {
                return Err("Incomplete Compose state requires reconciliation".into());
            }
            compose(runner, p, &file, &["stop"]).await?;
            let after = observe(runner, p).await?;
            if !after.network
                || after.services.len() != p.services.len()
                || after.services.values().any(|v| *v)
            {
                return Err("Compose stop verification failed".into());
            }
            Ok("Compose stack stopped".into())
        }
        ComposeAction::Purge => {
            if !empty {
                return Err("Remove the Compose runtime before purging data".into());
            }
            for volume in &before.volumes {
                run(runner, vec!["volume".into(), "rm".into(), volume.clone()])
                    .await
                    .map_err(|_| "Compose volume purge requires reconciliation")?;
            }
            let after = observe(runner, p).await?;
            if !after.volumes.is_empty() || !after.services.is_empty() || after.network {
                return Err("Compose volume purge requires reconciliation".into());
            }
            Ok("Compose volumes purged".into())
        }
        ComposeAction::Remove => {
            if !empty {
                compose(runner, p, &file, &["down"]).await?;
                let after = observe(runner, p).await?;
                if !after.services.is_empty() || after.network {
                    return Err("Compose removal requires reconciliation".into());
                }
            }
            Ok("Compose stack removed; named volumes preserved".into())
        }
    }
}

async fn rollback_new(
    runner: &dyn DockerRunner,
    p: &ComposePayload,
    file: &std::path::Path,
) -> Result<(), String> {
    let current = observe(runner, p)
        .await
        .map_err(|_| "Compose reconciliation required")?;
    if !current.services.is_empty() || current.network {
        compose(runner, p, file, &["down"])
            .await
            .map_err(|_| "Compose reconciliation required")?;
    }
    let after = observe(runner, p)
        .await
        .map_err(|_| "Compose reconciliation required")?;
    if !after.services.is_empty() || after.network {
        return Err("Compose reconciliation required".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use fusionpanel_agent_protocol::compose_v1::ComposeService;
    fn payload() -> ComposePayload {
        ComposePayload {
            tenant_id: Uuid::from_u128(1),
            node_id: Uuid::from_u128(2),
            stack_id: Uuid::from_u128(3),
            action: ComposeAction::Deploy,
            services: BTreeMap::from([(
                "app".into(),
                ComposeService {
                    image: format!("example/app@sha256:{}", "a".repeat(64)),
                    ports: vec![],
                    mounts: vec![],
                },
            )]),
        }
    }
    #[test]
    fn generated_definition_is_restricted_and_owned() {
        let p = payload();
        let config = definition(&p);
        assert_eq!(config["services"]["app"]["read_only"], true);
        assert_eq!(config["services"]["app"]["user"], "65534:65534");
        assert!(config["services"]["app"].get("volumes").is_none());
        assert!(owned(&config["services"]["app"]["labels"], &labels(&p)));
        let mut other = p.clone();
        other.tenant_id = Uuid::from_u128(4);
        assert!(!owned(
            &config["services"]["app"]["labels"],
            &labels(&other)
        ));
    }
}
