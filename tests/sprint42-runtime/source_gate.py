#!/usr/bin/env python3
"""Check source declarations without invoking host services or external tools."""
import pathlib
import sys

ROOT = pathlib.Path(__file__).resolve().parents[2]
CONTRACTS = {
    "dns_mail_host.rs": (
        "pub fn sign_bind_zone(",
        "pub fn sign_powerdns_zone(",
        "pub fn sync_mail_relay(",
    ),
    "php_wp_host.rs": (
        "pub fn apply_php_pool(",
        "pub fn wordpress_action(",
        "pub fn stage_wordpress_core(",
        "pub fn enable_isolated_redis(",
    ),
    "restic_driver.rs": (
        "pub async fn backup(",
        "pub async fn restore_staged(",
    ),
}
missing = []
for name, declarations in CONTRACTS.items():
    text = (ROOT / "crates" / "agent" / "src" / name).read_text()
    for declaration in declarations:
        if declaration not in text:
            missing.append(f"{name}: {declaration}")
if missing:
    print("Source declarations missing:", *missing, sep="\n", file=sys.stderr)
    sys.exit(1)
print("Source declarations present. This does not verify runtime behavior.")
print("BLOCKED: live BIND, PowerDNS, Postfix, Rspamd, PHP-FPM, Nginx, "
      "WordPress, Redis and Restic acceptance requires an independently "
      "provisioned disposable service fixture.")
