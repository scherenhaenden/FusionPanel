#!/usr/bin/env python3
"""Run the real, dependency-free Sprint 42 validation helpers in a temp dir.

This deliberately extracts only named pure functions. It does not execute
host drivers, access a network, or establish live service acceptance.
"""
import os
import pathlib
import subprocess
import tempfile

ROOT = pathlib.Path(__file__).resolve().parents[2]
SRC = ROOT / "crates" / "agent" / "src"


def extract(filename, name):
    source = (SRC / filename).read_text()
    marker = f"fn {name}("
    if source.count(marker) != 1:
        raise ValueError(f"Expected one definition of {marker} in {filename}")
    start = source.index(marker)
    brace = source.index("{", start)
    depth = 1
    pos = brace + 1
    # The selected helpers contain no braces inside strings or comments.
    while depth and pos < len(source):
        depth += (source[pos] == "{") - (source[pos] == "}")
        pos += 1
    if depth:
        raise ValueError(f"Unterminated function {name}")
    return source[start:pos]


FUNCTIONS = {
    "dns_mail_host.rs": ["valid_domain"],
    "php_wp_host.rs": ["unix_name"],
    "restic_driver.rs": [
        "component", "remote_path", "https_endpoint", "site_path_under", "site_path", "snapshot_id"
    ],
}

CASES = r'''
#[test]
fn dns_and_identity_inputs() {
    assert!(valid_domain("mail.fixture.test"));
    for input in ["", "a..b", "-bad.test", "a.test\n", "a;id.test"] {
        assert!(!valid_domain(input), "{input:?}");
    }
    assert!(unix_name("fp_site_123"));
    for input in ["root", "", "-u", "../site", "a;id", "a\nb"] {
        assert!(!unix_name(input), "{input:?}");
    }
}
#[test]
fn restic_paths_and_identifiers() {
    assert!(component("tenant-1"));
    assert!(!component(".."));
    assert!(!remote_path("/backups/../private"));
    assert!(remote_path("/backups/site"));
    assert!(site_path(Path::new("/srv/fusionpanel/sites/example.test")));
    for input in ["/", "/srv/fusionpanel/sites/../other", "/tmp/site"] {
        assert!(!site_path(Path::new(input)), "{input:?}");
    }
    assert!(snapshot_id(&"a".repeat(64)));
    assert!(!snapshot_id("latest"));
}
#[test]
fn restic_endpoint_validation() {
    assert!(https_endpoint("https://storage.example:9000"));
    for input in ["http://storage.example", "https://user@storage.example",
                  "https://storage.example/../private", "https://storage.example:0"] {
        assert!(!https_endpoint(input), "{input:?}");
    }
}
'''


def main():
    code = "use std::path::{Component, Path};\n"
    for filename, names in FUNCTIONS.items():
        for name in names:
            code += extract(filename, name) + "\n"
    code += CASES
    env = dict(os.environ, RUSTUP_AUTO_INSTALL="0")
    with tempfile.TemporaryDirectory(prefix="s42-validation-") as directory:
        path = pathlib.Path(directory)
        (path / "validation.rs").write_text(code)
        subprocess.run(["rustc", "--edition=2021", "--test", str(path / "validation.rs"),
                        "-o", str(path / "validation")], check=True, timeout=30, env=env)
        subprocess.run([str(path / "validation"), "--test-threads=1"],
                       check=True, timeout=10, env=env)
    print("Pure helper validation only. Live host gates remain BLOCKED.")


if __name__ == "__main__":
    main()
