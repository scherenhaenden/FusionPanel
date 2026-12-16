#!/usr/bin/env python3
"""Test-only Docker CLI adapter for real isolated rootless Podman."""
import json
import os
import pathlib
import subprocess
import sys
import uuid

root = pathlib.Path(os.environ["FP_S46_ROOT"])
prefix = json.loads((root / "docker-prefix.json").read_text())
refs = json.loads((root / "refs.json").read_text())
args = sys.argv[1:]
def owned(name):
    if name.startswith("fp-s46-"):
        return True
    project = os.environ.get("FP_S46_PROJECT")
    if not project:
        return False
    prefix = "fp-dep-" + uuid.UUID(project).hex[:8] + "-r"
    return name.startswith(prefix) and name[len(prefix):].isdigit()

if len(args) == 3 and args[:2] == ["image", "inspect"]:
    if args[2] not in refs:
        raise SystemExit("unrecognized pinned fixture image")
    os.execv(prefix[0], prefix + ["image", "inspect", refs[args[2]]])
if not args or args[0] not in ("run", "rm", "stop"):
    raise SystemExit("unsupported fixture command")
if args[0] == "run":
    if "--name" not in args or not owned(args[args.index("--name") + 1]):
        raise SystemExit("unrecognized fixture container")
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
    if not owned(args[-1]):
        raise SystemExit("unrecognized fixture container")
    if args[0] == "rm":
        # Preserve evidence before the real driver removes an unhealthy candidate.
        inspected = subprocess.run(prefix + ["container", "inspect", args[-1]],
                                   capture_output=True, text=True, timeout=20)
        if inspected.returncode == 0:
            try:
                info = json.loads(inspected.stdout)[0]
                logs = subprocess.run(prefix + ["logs", "--tail", "20", args[-1]],
                                      capture_output=True, text=True, timeout=20)
                diagnostic = {"name": args[-1], "state": info.get("State"),
                              "ports": info.get("NetworkSettings", {}).get("Ports"),
                              "logs": (logs.stdout + logs.stderr)[-2000:]}
                with (root / "container-diagnostics.log").open("a") as out:
                    out.write(json.dumps(diagnostic) + "\n")
            except (ValueError, KeyError, subprocess.TimeoutExpired):
                pass
os.execv(prefix[0], prefix + args)
