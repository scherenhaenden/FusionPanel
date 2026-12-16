#!/usr/bin/env python3
"""Render the Rust SDK from its template and the canonical contract versions."""
import argparse
import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parents[2]
CONTRACT = ROOT / "crates/control-store/src/contracts_ext.rs"
TEMPLATE = ROOT / "sdks/rust/templates/lib.rs.in"
OUTPUT = ROOT / "sdks/rust/src/lib.rs"


def contract_version(source, name):
    match = re.search(rf'^pub const {name}: &str = "([0-9]+\.[0-9]+\.[0-9]+)";$', source, re.M)
    if not match:
        raise ValueError(f"Missing or invalid {name}")
    return match.group(1)


def render():
    source = CONTRACT.read_text(encoding="utf-8")
    result = TEMPLATE.read_text(encoding="utf-8")
    for name in ("CONTRACT_SPEC_VERSION", "OPENAPI_VERSION"):
        result = result.replace(f"@{name}@", contract_version(source, name))
    if not result.startswith("#![forbid(unsafe_code)]\n"):
        raise ValueError("Rust SDK template must forbid unsafe code")
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="Fail if the checked-in SDK differs")
    args = parser.parse_args()
    rendered = render()
    if args.check:
        if not OUTPUT.exists() or OUTPUT.read_text(encoding="utf-8") != rendered:
            print("Rust SDK is stale; run python3 scripts/ci/generate_rust_sdk.py", file=sys.stderr)
            return 1
        print("Rust SDK is up to date.")
    else:
        OUTPUT.write_text(rendered, encoding="utf-8")
        print(f"Generated {OUTPUT.relative_to(ROOT)}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
