#!/usr/bin/env python3
"""Exercise the real product API against the isolated guest's K3s server."""
import json
import os
import secrets
import subprocess
import time
import urllib.error
import urllib.request
import uuid
from pathlib import Path

payload = Path("/mnt/fp")
root = Path("/etc/fusionpanel/s48")
root.mkdir(parents=True, mode=0o700, exist_ok=True)
os.chmod(root, 0o700)

def run(args, **kw):
    try:
        return subprocess.check_output(args, text=True, timeout=180, stderr=subprocess.DEVNULL, **kw).strip()
    except subprocess.SubprocessError:
        raise RuntimeError("fixture command failed") from None

def wait(label, fn, seconds=300):
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        try:
            if fn():
                return
        except (OSError, ValueError, RuntimeError, subprocess.SubprocessError):
            pass
        time.sleep(2)
    raise RuntimeError(label + " timed out")

ctl = ["/usr/local/bin/k3s", "kubectl"]
wait("K3s readiness", lambda: run(ctl + ["get", "--raw=/readyz"]) == "ok", 900)
ctr = ["/usr/local/bin/k3s", "ctr", "--namespace", "k8s.io"]
run(ctr + ["images", "import", str(payload / "workload.tar")])
lines = run(ctr + ["images", "list"]).splitlines()
entry = next(line.split() for line in lines if line.startswith("fp.local/fixture:v1 "))
image = "fp.local/fixture@" + entry[2]
assert image.startswith("fp.local/fixture@sha256:")
run(ctr + ["images", "tag", "fp.local/fixture:v1", image])
run(ctl + ["create", "namespace", "tenant-s48"])

password, admin = secrets.token_hex(24), secrets.token_hex(32)
db = str(root / "panel.sqlite")
bootstrap = json.loads(run([str(payload / "fusionpanel-cli"), "--json", "bootstrap", "operator",
    "--database-url", db, "--username", "s48-admin", "--password", password]))
inventory = root / "inventory.json"
inventory.write_text("[]")
os.chmod(inventory, 0o600)
env = dict(os.environ, FUSIONPANEL_ADMIN_TOKEN=admin, FUSIONPANEL_DATABASE_URL=db,
    FUSIONPANEL_LISTEN="127.0.0.1:8080", FUSIONPANEL_K8S_INVENTORY=str(inventory))
api = subprocess.Popen([str(payload / "fusionpanel-api")], env=env,
    stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
def request(method, endpoint, data=None, expected=200, headers=None):
    h = {"Authorization": "Bearer " + admin, "x-fusionpanel-tenant-id": bootstrap["tenant_id"],
         "Content-Type": "application/json", **(headers or {})}
    req = urllib.request.Request("http://127.0.0.1:8080" + endpoint, method=method,
        headers=h, data=None if data is None else json.dumps(data).encode())
    with urllib.request.urlopen(req, timeout=120) as response:
        if response.status != expected:
            raise RuntimeError("unexpected HTTP status")
        return json.load(response)

try:
    wait("FusionPanel readiness", lambda: request("GET", "/v1/health")["status"] == "ok", 120)
    site = request("POST", "/v1/websites", {"kind": "static", "domain": "s48.example.test",
        "document_root": "/srv/fusionpanel/sites/s48.example.test"}, 202,
        {"idempotency-key": str(uuid.uuid4())})["site"]
    cluster = str(uuid.uuid4())
    inventory.write_text(json.dumps([{"cluster_id": cluster, "tenant_id": bootstrap["tenant_id"],
        "name": "fixture", "kubeconfig": "/etc/rancher/k3s/k3s.yaml", "context": "default",
        "namespace": "tenant-s48", "ingress_class": "nginx", "cluster_issuer": None,
        "allowed_images": [image]}]))
    endpoint = "/v1/kubernetes/clusters/" + cluster + "/sites/" + site["id"]
    request("PUT", endpoint, {"image": image, "port": 8080, "replicas": 1, "tls": False})
    name = "fp-" + site["id"]
    def ready():
        deployment = json.loads(run(ctl + ["-n", "tenant-s48", "get", "deployment", name, "-o", "json"]))
        return deployment.get("status", {}).get("readyReplicas", 0) == 1
    wait("workload readiness", ready, 300)
    def logs():
        return "fusionpanel-s48-workload-ready" in request("GET", endpoint + "/logs")["logs"]
    wait("workload logs", logs, 90)
    request("POST", endpoint + "/scale", {"replicas": 2})
    def scaled():
        deployment = json.loads(run(ctl + ["-n", "tenant-s48", "get", "deployment", name, "-o", "json"]))
        return deployment.get("status", {}).get("readyReplicas", 0) == 2
    wait("scaled workload readiness", scaled, 300)
    request("POST", endpoint + "/scale", {"replicas": 0})
    request("DELETE", endpoint)
    wait("resource deletion", lambda: len(request("GET", endpoint)["objects"]) == 0, 120)
    print("FP_S48_K3S_PASS real workload, logs, scale and deletion", flush=True)
finally:
    api.terminate()
    try:
        api.wait(timeout=10)
    except subprocess.TimeoutExpired:
        api.kill()
        api.wait()
