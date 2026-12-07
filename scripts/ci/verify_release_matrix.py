#!/usr/bin/env python3
import json
import os
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
MANIFEST = ROOT / "scripts" / "release" / "rc_matrix.json"
DOC = ROOT / "docs" / "releases" / "SPRINT_20_RELEASE_MATRIX.md"


def main() -> int:
    if not MANIFEST.is_file():
        print(f"MISSING manifest: {MANIFEST}", file=sys.stderr)
        return 1
    if not DOC.is_file():
        print(f"MISSING doc: {DOC}", file=sys.stderr)
        return 1

    data = json.loads(MANIFEST.read_text(encoding="utf-8"))
    missing = []
    non_exec = []

    for gate in data.get("gates", []):
        for rel in gate.get("manifests", []):
            p = ROOT / rel
            if not p.is_file():
                missing.append(rel)
        for rel in gate.get("e2e_runners", []):
            p = ROOT / rel
            if not p.is_file():
                missing.append(rel)
            elif not os.access(p, os.X_OK):
                non_exec.append(rel)

    if missing:
        print(f"ERROR: missing paths in rc_matrix.json: {missing}", file=sys.stderr)
        return 1
    if non_exec:
        print(f"ERROR: non-executable E2E runners: {non_exec}", file=sys.stderr)
        return 1

    for script in ("scripts/ci/audit_unsafe.sh", "scripts/ci/check_mock_bypasses.sh"):
        subprocess.run([str(ROOT / script)], cwd=ROOT, check=True)

    print(
        f"RC matrix verified ({data['release_candidate']}): "
        f"{len(data['gates'])} sprint groups, all manifests and E2E runners present."
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
