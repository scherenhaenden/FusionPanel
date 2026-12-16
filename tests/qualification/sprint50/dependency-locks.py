#!/usr/bin/env python3
"""Check the exact tracked lockfiles and any explicitly generated test locks."""
import json
import pathlib
import subprocess
import sys
import tomllib

tracked = subprocess.check_output(["git", "ls-files", "*Cargo.lock"], text=True).splitlines()
for name in tracked + sys.argv[1:]:
    packages = tomllib.loads(pathlib.Path(name).read_text())["package"]
    bad = [p["version"] for p in packages if p["name"] == "protobuf"]
    if bad:
        raise SystemExit(f"{name}: protobuf unexpectedly resolved: {bad}")
    print(f"{name}: no protobuf")
lock = json.loads(pathlib.Path("frontend/package-lock.json").read_text())
versions = [p["version"] for name, p in lock["packages"].items() if name.endswith("/glob")]
if not versions:
    raise SystemExit("No glob in frontend lock")
for version in versions:
    parts = tuple(map(int, version.split(".")))
    if parts < (14, 0, 6):
        raise SystemExit(f"Unpatched glob in frontend lock: {version}")
print("Frontend glob versions:", ", ".join(versions))
