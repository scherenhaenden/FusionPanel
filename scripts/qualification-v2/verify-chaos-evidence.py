#!/usr/bin/env python3
"""Verify the bounded CI fixture evidence without claiming application failover."""
import argparse
import json
import re
from pathlib import Path

REQUIRED = {
    "setup", "chaos_partition", "chaos_node_kill", "database_failover",
    "disaster_recovery", "chaos_disk_full", "complete", "cleanup",
}
SCOPE = "isolated PostgreSQL infrastructure; manual promotion"


def validate(report, commit):
    if not re.fullmatch(r"[0-9a-f]{40}", commit) or report.get("commit") != commit:
        raise ValueError("commit mismatch")
    if report.get("scope") != SCOPE:
        raise ValueError("unexpected evidence scope")
    if not re.fullmatch(r"sha256:[0-9a-f]{64}", report.get("image_id", "")):
        raise ValueError("missing immutable image identity")
    gates = report.get("gates", {})
    for gate in REQUIRED:
        if gates.get(gate, {}).get("status") != "pass":
            raise ValueError(f"{gate} did not pass")
    return True


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("report", type=Path)
    parser.add_argument("--commit", required=True)
    args = parser.parse_args()
    validate(json.loads(args.report.read_text()), args.commit)
    print("Verified isolated PostgreSQL infrastructure evidence")


if __name__ == "__main__":
    main()
