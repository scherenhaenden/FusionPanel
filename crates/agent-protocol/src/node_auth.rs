//! Authentication for the node heartbeat endpoint. The bearer token is also
//! the HMAC key. Requests require TLS outside loopback and a fresh nonce.
use hmac::{Hmac, Mac};
use sha2::Sha256;
use uuid::Uuid;

type HmacSha256 = Hmac<Sha256>;

fn heartbeat_message(node: Uuid, timestamp: i64, nonce: Uuid) -> String {
    format!("fusionpanel-node-heartbeat-v1\n{node}\n{timestamp}\n{nonce}\n")
}

pub fn sign_heartbeat(token: &str, node: Uuid, timestamp: i64, nonce: Uuid) -> Option<String> {
    if token.is_empty() {
        return None;
    }
    let mut mac = HmacSha256::new_from_slice(token.as_bytes()).ok()?;
    mac.update(heartbeat_message(node, timestamp, nonce).as_bytes());
    Some(hex::encode(mac.finalize().into_bytes()))
}

pub fn verify_heartbeat(
    token: &str,
    node: Uuid,
    timestamp: i64,
    nonce: Uuid,
    signature: &str,
) -> bool {
    if token.is_empty() || signature.len() != 64 {
        return false;
    }
    let Ok(bytes) = hex::decode(signature) else {
        return false;
    };
    let Ok(mut mac) = HmacSha256::new_from_slice(token.as_bytes()) else {
        return false;
    };
    mac.update(heartbeat_message(node, timestamp, nonce).as_bytes());
    mac.verify_slice(&bytes).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signature_binds_node_time_and_nonce() {
        let node = Uuid::new_v4();
        let nonce = Uuid::new_v4();
        let signature = sign_heartbeat("secret", node, 123, nonce).unwrap();
        assert!(verify_heartbeat("secret", node, 123, nonce, &signature));
        assert!(!verify_heartbeat("other", node, 123, nonce, &signature));
        assert!(!verify_heartbeat(
            "secret",
            Uuid::new_v4(),
            123,
            nonce,
            &signature
        ));
        assert!(!verify_heartbeat("secret", node, 124, nonce, &signature));
        assert!(!verify_heartbeat(
            "secret",
            node,
            123,
            Uuid::new_v4(),
            &signature
        ));
        assert!(!verify_heartbeat("secret", node, 123, nonce, "invalid"));
    }
}
