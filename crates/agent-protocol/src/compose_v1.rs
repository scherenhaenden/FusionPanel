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
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ComposePort {
    pub published: u16,
    pub target: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ComposeService {
    pub image: String,
    #[serde(default)]
    pub ports: Vec<ComposePort>,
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
            for port in &service.ports {
                if port.published < 1024 || port.target == 0 || !published.insert(port.published) {
                    return Err(ValidationError::InvalidContainerPorts);
                }
            }
        }
        Ok(())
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
    let mut ports = false;
    let mut root = false;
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
        if !root {
            if indent != 0 || text != "services:" {
                return Err("Only services are supported");
            }
            root = true;
            continue;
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
                },
            );
            current = Some(name.to_string());
            ports = false;
        } else if indent == 4 {
            let name = current.as_ref().ok_or("Missing service")?;
            let service = services.get_mut(name).ok_or("Missing service")?;
            if let Some(value) = text.strip_prefix("image: ") {
                if !service.image.is_empty() {
                    return Err("Duplicate image");
                }
                let image = scalar(value)?;
                if !valid_pinned_image_ref(image) {
                    return Err("Images must be digest pinned");
                }
                service.image = image.to_string();
                ports = false;
            } else if text == "ports:" && !ports && service.ports.is_empty() {
                ports = true;
            } else {
                return Err("Unsupported service property");
            }
        } else if indent == 6 && ports {
            let value = scalar(text.strip_prefix("- ").ok_or("Invalid port")?)?;
            let pieces: Vec<_> = value.split(':').collect();
            if pieces.len() != 3 || pieces[0] != "127.0.0.1" {
                return Err("Only loopback TCP port mappings are supported");
            }
            let published = pieces[1].parse::<u16>().map_err(|_| "Invalid port")?;
            let target = pieces[2].parse::<u16>().map_err(|_| "Invalid port")?;
            services
                .get_mut(current.as_ref().ok_or("Missing service")?)
                .ok_or("Missing service")?
                .ports
                .push(ComposePort { published, target });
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
