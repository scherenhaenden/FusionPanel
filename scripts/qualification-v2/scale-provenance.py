#!/usr/bin/env python3
"""Run or verify bounded Sprint 50 scale evidence. Hashes provide integrity, not signatures."""
import argparse
import datetime
import hashlib
import json
import os
from pathlib import Path
import platform
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[2]
SOURCES = ("crates/control-store/examples/s50_scale.rs",
           "scripts/qualification-v2/scale-provenance.py")
COMMAND = ["cargo", "run", "--locked", "--release", "-p",
           "fusionpanel-control-store", "--example", "s50_scale"]
FILES = ("scale.json", "provenance.json")


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def output(command):
    return subprocess.check_output(command, cwd=ROOT, text=True, timeout=30).strip()


def clean_head():
    if output(["git", "status", "--porcelain", "--untracked-files=normal"]):
        raise ValueError("a clean checkout is required")
    return output(["git", "rev-parse", "HEAD"])


def validate_report(path):
    report = json.loads(path.read_text())
    if report.get("schema") != 1 or report.get("status") != "pass":
        raise ValueError("benchmark did not complete successfully")
    levels = report["levels"]
    if [v["tenants"] for v in levels] != [10, 100, 500]:
        raise ValueError("unexpected benchmark levels")
    for v in levels:
        n = v["tenants"]
        latency = v["warm_list_latency"]
        if (v["resources_per_tenant"] != 20 or v["resources"] != n * 20
                or v["list_rounds"] != 3 or latency["samples"] != n * 3
                or v["insert_us"] <= 0 or v["inserts_per_second"] <= 0
                or not v["persistence_and_scope_verified"]
                or not 0 <= latency["p50_us"] <= latency["p95_us"] <= latency["max_us"]):
            raise ValueError("invalid benchmark measurements")


def write_sums(directory):
    (directory / "SHA256SUMS").write_text("".join(
        f"{digest(directory / name)}  {name}\n" for name in FILES))


def run(directory):
    head = clean_head()
    directory = directory.resolve()
    if directory == ROOT or ROOT in directory.parents:
        raise ValueError("output must be outside the checkout")
    directory.mkdir(parents=False, exist_ok=False)
    started = datetime.datetime.now(datetime.timezone.utc).isoformat()
    env = dict(os.environ, CARGO_BUILD_JOBS="2", CARGO_INCREMENTAL="0")
    with (directory / "scale.json").open("w") as stream:
        subprocess.run(COMMAND, cwd=ROOT, env=env, stdout=stream, timeout=900, check=True)
    validate_report(directory / "scale.json")
    if clean_head() != head:
        raise ValueError("checkout changed during benchmark")
    manifest = {
        "schema": 1, "commit": head,
        "tree": output(["git", "rev-parse", "HEAD^{tree}"]),
        "started_utc": started,
        "finished_utc": datetime.datetime.now(datetime.timezone.utc).isoformat(),
        "command": COMMAND, "build_jobs": 2, "profile": "release",
        "platform": platform.platform(), "machine": platform.machine(),
        "rustc": output(["rustc", "--version"]), "cargo": output(["cargo", "--version"]),
        "github_run_id": os.environ.get("GITHUB_RUN_ID"),
        "github_run_attempt": os.environ.get("GITHUB_RUN_ATTEMPT"),
        "source_sha256": {name: digest(ROOT / name) for name in SOURCES},
        "report_sha256": digest(directory / "scale.json"),
        "authentication": "unsigned; verify the originating workflow run separately",
    }
    (directory / "provenance.json").write_text(json.dumps(manifest, indent=2) + "\n")
    write_sums(directory)
    verify(directory, head)


def verify(directory, expected):
    manifest = json.loads((directory / "provenance.json").read_text())
    if manifest.get("schema") != 1 or manifest.get("commit") != expected:
        raise ValueError("unexpected provenance commit")
    if clean_head() != expected or manifest["tree"] != output(["git", "rev-parse", "HEAD^{tree}"]):
        raise ValueError("checkout does not match expected commit")
    if manifest["command"] != COMMAND:
        raise ValueError("unexpected benchmark command")
    if manifest["source_sha256"] != {name: digest(ROOT / name) for name in SOURCES}:
        raise ValueError("source digest mismatch")
    if manifest["report_sha256"] != digest(directory / "scale.json"):
        raise ValueError("report digest mismatch")
    expected_sums = "".join(f"{digest(directory / name)}  {name}\n" for name in FILES)
    if (directory / "SHA256SUMS").read_text() != expected_sums:
        raise ValueError("artifact checksum mismatch")
    validate_report(directory / "scale.json")
    print(f"Verified unsigned scale evidence for {expected}")


def main():
    parser = argparse.ArgumentParser()
    sub = parser.add_subparsers(dest="action", required=True)
    run_parser = sub.add_parser("run")
    run_parser.add_argument("--output", type=Path, required=True)
    verify_parser = sub.add_parser("verify")
    verify_parser.add_argument("--directory", type=Path, required=True)
    verify_parser.add_argument("--expected-commit", required=True)
    args = parser.parse_args()
    try:
        if args.action == "run":
            run(args.output)
        else:
            verify(args.directory, args.expected_commit)
    except (OSError, ValueError, KeyError, TypeError, subprocess.SubprocessError) as exc:
        print(f"Scale evidence failed: {exc}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
