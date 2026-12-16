#!/usr/bin/env python3
"""Create a minimal Docker archive for the isolated K3s fixture."""
import hashlib
import io
import json
import sys
import tarfile
from pathlib import Path

def encode(value):
    return json.dumps(value, separators=(",", ":"), sort_keys=True).encode()

def digest(data):
    return hashlib.sha256(data).hexdigest()

def add(tar, name, data, mode=0o644):
    item = tarfile.TarInfo(name)
    item.size, item.mode, item.mtime = len(data), mode, 0
    tar.addfile(item, io.BytesIO(data))

binary = Path(sys.argv[1]).read_bytes()
layer = io.BytesIO()
with tarfile.open(fileobj=layer, mode="w") as tar:
    add(tar, "workload", binary, 0o755)
layer = layer.getvalue()
config = encode({"architecture": "amd64", "os": "linux",
    "config": {"User": "65534:65534", "Entrypoint": ["/workload"]},
    "rootfs": {"type": "layers", "diff_ids": ["sha256:" + digest(layer)]},
    "history": [{"created_by": "FusionPanel isolated fixture"}]})
config_name = digest(config) + ".json"
manifest = encode([{"Config": config_name, "RepoTags": ["fp.local/fixture:v1"], "Layers": ["layer.tar"]}])
with tarfile.open(sys.argv[2], "w") as tar:
    add(tar, config_name, config)
    add(tar, "layer.tar", layer)
    add(tar, "manifest.json", manifest)
