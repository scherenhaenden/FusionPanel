#!/usr/bin/env python3
"""Test-only Docker CLI adapter for real isolated rootless Podman."""
import json
import os
import pathlib
import subprocess
import sys

root = pathlib.Path(os.environ["FP_S46_ROOT"])
prefix = json.loads((root / "docker-prefix.json").read_text())
refs = json.loads((root / "refs.json").read_text())
args = sys.argv[1:]
if not args or args[0] not in ("run", "rm", "stop"):
    raise SystemExit("unsupported fixture command")
if args[0] == "run":
    if args[-1] not in refs:
        raise SystemExit("unrecognized pinned fixture image")
    image_id = refs[args[-1]]
    inspected = subprocess.run(prefix + ["image", "inspect", "--format", "{{.Id}}", image_id],
                               check=True, capture_output=True, text=True, timeout=20)
    if inspected.stdout.strip().removeprefix("sha256:") != image_id:
        raise SystemExit("local image identity changed")
    args = ["run", "--pull=never", "--network", "slirp4netns:allow_host_loopback=false",
            "--cap-drop", "all", "--security-opt", "no-new-privileges", "--user", "65534:65534",
            *args[1:-1], image_id]
else:
    if not args[-1].startswith("fp-s46-"):
        raise SystemExit("unrecognized fixture container")
os.execv(prefix[0], prefix + args)
