#![forbid(unsafe_code)]

use crate::{valid_pinned_image_ref, ValidationError};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ComposeAction {
    Deploy,
    Stop,
    Remove,
    Purge,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ComposePort {
    pub published: u16,
    pub target: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ComposeMount {
    pub source: String,
    pub target: String,
    #[serde(default)]
    pub read_only: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ComposeService {
    pub image: String,
    #[serde(default)]
    pub ports: Vec<ComposePort>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mounts: Vec<ComposeMount>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ComposePayload {
    pub tenant_id: Uuid,
    pub node_id: Uuid,
    pub stack_id: Uuid,
    pub action: ComposeAction,
    pub services: BTreeMap<String, ComposeService>,
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 32
        && name.as_bytes()[0].is_ascii_lowercase()
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn valid_target(target: &str) -> bool {
    if target == "/data" {
        return true;
    }
    let Some(rest) = target.strip_prefix("/data/") else {
        return false;
    };
    target.len() <= 128
        && rest.split('/').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
        })
}

impl ComposePayload {
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.tenant_id.is_nil()
            || self.node_id.is_nil()
            || self.stack_id.is_nil()
            || self.services.is_empty()
            || self.services.len() > 8
        {
            return Err(ValidationError::InvalidContainerName);
        }
        let mut published = BTreeSet::new();
        let mut volumes = BTreeSet::new();
        for (name, service) in &self.services {
            if !valid_name(name) {
                return Err(ValidationError::InvalidContainerName);
            }
            if !valid_pinned_image_ref(&service.image) {
                return Err(ValidationError::InvalidContainerImage);
            }
            if service.ports.len() > 4 {
                return Err(ValidationError::InvalidContainerPorts);
            }
            if service.mounts.len() > 4 {
                return Err(ValidationError::InvalidContainerPorts);
            }
            let mut targets = BTreeSet::new();
            for mount in &service.mounts {
                if !valid_name(&mount.source)
                    || !valid_target(&mount.target)
                    || !targets.insert(&mount.target)
                {
                    return Err(ValidationError::InvalidContainerPorts);
                }
                volumes.insert(&mount.source);
            }
            for port in &service.ports {
                if port.published < 1024 || port.target == 0 || !published.insert(port.published) {
                    return Err(ValidationError::InvalidContainerPorts);
                }
            }
        }
        if volumes.len() > 8 {
            return Err(ValidationError::InvalidContainerPorts);
        }
        Ok(())
    }

    pub fn volume_names(&self) -> BTreeSet<String> {
        self.services
            .values()
            .flat_map(|s| s.mounts.iter().map(|m| m.source.clone()))
            .collect()
    }
}

/// Parse the deliberately restricted Compose syntax accepted for execution.
/// The original YAML is never passed to the container engine.
pub fn parse_compose_subset(input: &str) -> Result<BTreeMap<String, ComposeService>, &'static str> {
    if input.len() > 32 * 1024 {
        return Err("Compose definition is too large");
    }
    let mut services = BTreeMap::<String, ComposeService>::new();
    let mut current: Option<String> = None;
    let mut list = "";
    let mut section = "";
    let mut declared = BTreeSet::new();
    for raw in input.lines() {
        if raw.contains('\t') || raw.contains('\r') {
            return Err("Unsupported Compose syntax");
        }
        let line = raw.trim_end();
        let text = line.trim_start();
        if text.is_empty() || text.starts_with('#') {
            continue;
        }
        let indent = line.len() - text.len();
        if indent == 0 {
            match (section, text) {
                ("", "services:") => section = "services",
                ("services", "volumes:") => {
                    section = "volumes";
                    current = None;
                }
                _ => return Err("Unsupported Compose section"),
            }
            list = "";
            continue;
        }
        if section == "volumes" {
            if indent != 2 || !text.ends_with(':') {
                return Err("Only managed named volumes are supported");
            }
            let name = &text[..text.len() - 1];
            if !valid_name(name) || !declared.insert(name.to_string()) {
                return Err("Invalid or duplicate volume");
            }
            continue;
        }
        if section != "services" {
            return Err("Missing services");
        }
        if indent == 2 && text.ends_with(':') {
            let name = &text[..text.len() - 1];
            if !valid_name(name) || services.contains_key(name) {
                return Err("Invalid or duplicate service name");
            }
            services.insert(
                name.to_string(),
                ComposeService {
                    image: String::new(),
                    ports: Vec::new(),
                    mounts: Vec::new(),
                },
            );
            current = Some(name.to_string());
            list = "";
        } else if indent == 4 {
            let service = services
                .get_mut(current.as_ref().ok_or("Missing service")?)
                .ok_or("Missing service")?;
            if let Some(value) = text.strip_prefix("image: ") {
                if !service.image.is_empty() {
                    return Err("Duplicate image");
                }
                let image = scalar(value)?;
                if !valid_pinned_image_ref(image) {
                    return Err("Images must be digest pinned");
                }
                service.image = image.to_string();
                list = "";
            } else if text == "ports:" && service.ports.is_empty() && list != "ports" {
                list = "ports";
            } else if text == "volumes:" && service.mounts.is_empty() && list != "volumes" {
                list = "volumes";
            } else {
                return Err("Unsupported service property");
            }
        } else if indent == 6 && !list.is_empty() {
            let value = scalar(text.strip_prefix("- ").ok_or("Invalid list entry")?)?;
            let service = services
                .get_mut(current.as_ref().ok_or("Missing service")?)
                .ok_or("Missing service")?;
            let pieces: Vec<_> = value.split(':').collect();
            if list == "ports" {
                if pieces.len() != 3 || pieces[0] != "127.0.0.1" {
                    return Err("Only loopback TCP port mappings are supported");
                }
                let published = pieces[1].parse::<u16>().map_err(|_| "Invalid port")?;
                let target = pieces[2].parse::<u16>().map_err(|_| "Invalid port")?;
                service.ports.push(ComposePort { published, target });
            } else if list == "volumes" {
                if !(pieces.len() == 2 || (pieces.len() == 3 && pieces[2] == "ro")) {
                    return Err("Only named volume mounts are supported");
                }
                service.mounts.push(ComposeMount {
                    source: pieces[0].into(),
                    target: pieces[1].into(),
                    read_only: pieces.len() == 3,
                });
            } else {
                return Err("Unsupported service list");
            }
        } else {
            return Err("Unsupported Compose syntax");
        }
    }
    let probe = ComposePayload {
        tenant_id: Uuid::from_u128(1),
        node_id: Uuid::from_u128(1),
        stack_id: Uuid::from_u128(1),
        action: ComposeAction::Deploy,
        services: services.clone(),
    };
    if probe.volume_names() != declared {
        return Err("Named volumes must be declared and used");
    }
    probe
        .validate()
        .map_err(|_| "Invalid Compose service specification")?;
    Ok(services)
}

fn scalar(value: &str) -> Result<&str, &'static str> {
    let value = value.trim();
    if value.starts_with('"') || value.as_bytes().first() == Some(&39) {
        let quote = value.as_bytes()[0] as char;
        if value.len() < 2 || !value.ends_with(quote) {
            return Err("Invalid quoted value");
        }
        Ok(&value[1..value.len() - 1])
    } else {
        Ok(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn image() -> String {
        format!("example/app@sha256:{}", "a".repeat(64))
    }
    #[test]
    fn managed_volume_syntax_is_scoped() {
        let yaml = format!("services:\n  app:\n    image: {}\n    volumes:\n      - data:/data\nvolumes:\n  data:\n", image());
        let services = parse_compose_subset(&yaml).unwrap();
        assert_eq!(services["app"].mounts[0].source, "data");
        for bad in [
            yaml.replace("data:/data", "/tmp:/data"),
            yaml.replace("data:/data", "data:/etc"),
            yaml.replace("  data:\n", "  data:\n    external: true\n"),
            yaml.replace("data:/data", "data:/data/../etc"),
        ] {
            assert!(parse_compose_subset(&bad).is_err());
        }
    }
    #[test]
    fn restricted_compose_rejects_unsafe_properties_and_ports() {
        let yaml = format!(
            "services:\n  app:\n    image: {}\n    ports:\n      - \"127.0.0.1:8080:80\"\n",
            image()
        );
        assert_eq!(
            parse_compose_subset(&yaml).unwrap()["app"].ports[0].published,
            8080
        );
        for extra in [
            "    privileged: true",
            "    volumes:\n      - /:/host",
            "    network_mode: host",
            "    environment:\n      SECRET: value",
            "    ports:\n      - \"0.0.0.0:8080:80\"",
        ] {
            assert!(parse_compose_subset(&format!(
                "services:\n  app:\n    image: {}\n{extra}\n",
                image()
            ))
            .is_err());
        }
        assert!(parse_compose_subset("services:\n  app:\n    image: nginx:latest\n").is_err());
    }
}
