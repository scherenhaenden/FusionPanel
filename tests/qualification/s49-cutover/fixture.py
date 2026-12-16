#!/usr/bin/env python3
"""Real API/agents/S3/HTTP fixture inside an isolated hosted-runner container."""
import http.server
import json
import os
from pathlib import Path
import secrets
import sqlite3
import subprocess
import threading
import time
import urllib.error
import urllib.request
import uuid

if (os.environ.get("GITHUB_ACTIONS"), os.environ.get("RUNNER_ENVIRONMENT"),
        os.environ.get("FP_S49_CUTOVER_FIXTURE")) != ("true", "github-hosted", "true"):
    raise SystemExit("Hosted isolated fixture required")

root = Path("/srv/fp-s49-cutover")
root.mkdir(mode=0o755)
for name in ("source", "source-journal", "staging", "old", "releases"):
    (root / name).mkdir(mode=0o755)
(root / "old/health.txt").write_bytes(b"old content")
(root / "source/health.txt").write_bytes(b"bad release")
(root / "live").symlink_to(root / "old")
admin = secrets.token_hex(32)
tenant, foreign, site = (str(uuid.uuid4()) for _ in range(3))
db = root / "control.db"
base = "http://127.0.0.1:18080"
children = []


def config(name, value):
    path = root / name
    path.write_text(json.dumps(value))
    path.chmod(0o600)
    return str(path)


def call(method, path, body=None, tenant_id=tenant, expect=200):
    headers = {"Authorization": "Bearer " + admin, "X-FusionPanel-Tenant-ID": tenant_id}
    if body is not None:
        headers["Content-Type"] = "application/json"
    req = urllib.request.Request(base + path, method=method, headers=headers,
                                 data=None if body is None else json.dumps(body).encode())
    try:
        with urllib.request.urlopen(req, timeout=10) as res:
            status, data = res.status, res.read()
    except urllib.error.HTTPError as error:
        status, data = error.code, error.read()
    if expect == "client_error":
        assert 400 <= status < 500, (path, status)
    else:
        assert status == expect, (path, status)
    return json.loads(data) if data else None


def wait_ready():
    for _ in range(100):
        if children[0].poll() is not None:
            raise RuntimeError("API exited during startup")
        try:
            urllib.request.urlopen(base + "/v1/health", timeout=1).close()
            return
        except (urllib.error.URLError, TimeoutError):
            time.sleep(.2)
    raise RuntimeError("API startup timed out")


def job(job_id, state):
    for _ in range(100):
        result = call("GET", "/v1/jobs/" + job_id)["job"]
        if result["state"] in ("succeeded", "failed", "cancelled"):
            assert result["state"] == state, (job_id, result["state"], result.get("error_text"))
            return
        time.sleep(1)
    raise RuntimeError("Job timed out: " + job_id)


class Probe(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        if self.path != "/health.txt":
            self.send_error(404)
            return
        content = (root / "live/health.txt").read_bytes()
        if content == b"bad release":
            self.send_error(503)
            return
        self.send_response(200)
        self.send_header("Content-Length", str(len(content)))
        self.end_headers()
        self.wfile.write(content)

    def log_message(self, *_):
        pass


def probe():
    with urllib.request.urlopen("http://127.0.0.1:18081/health.txt", timeout=5) as response:
        return response.read()


def relay(transfer):
    path = "/v1/mobility/relay/" + site
    common = {"transfer_id": transfer, "target_node_id": target}
    exported = call("POST", path, {**common, "phase": "export"}, expect=202)["job_id"]
    job(exported, "succeeded")
    imported = call("POST", path, {**common, "phase": "import", "export_job_id": exported},
                    expect=202)["job_id"]
    job(imported, "succeeded")
    return imported


def cutover(transfer, imported, action, state):
    path = "/v1/mobility/cutover/" + site
    body = {"transfer_id": transfer, "target_node_id": target, "import_job_id": imported,
            "operation_id": str(uuid.uuid4()), "action": action}
    response = call("POST", path, body, expect=202)
    assert response["public_cutover"] is False
    replay = call("POST", path, body, expect=202)
    assert replay["job_id"] == response["job_id"]
    job(response["job_id"], state)
    return body


server = http.server.ThreadingHTTPServer(("127.0.0.1", 18081), Probe)
thread = threading.Thread(target=server.serve_forever, daemon=True)
thread.start()
try:
    env = {**os.environ, "FUSIONPANEL_ADMIN_TOKEN": admin, "FUSIONPANEL_LISTEN": "127.0.0.1:18080",
           "FUSIONPANEL_DATABASE_URL": str(db)}
    children.append(subprocess.Popen(["fusionpanel-api"], env=env, stdout=subprocess.DEVNULL,
                                     stderr=subprocess.DEVNULL))
    wait_ready()
    with sqlite3.connect(db, timeout=10) as conn:
        for tenant_id in (tenant, foreign):
            conn.execute("INSERT INTO resources VALUES (?, ?, ?, 1, '{}', NULL)",
                         (str(uuid.uuid4()), tenant_id, '"PlatformManaged"'))
    nodes = []
    for name in ("s49-source", "s49-target"):
        node = call("POST", "/v1/nodes/register", {"name": name}, expect=201)
        call("POST", "/v1/nodes/" + node["node_id"] + "/tenant", {"tenant_id": tenant})
        nodes.append(node)
    source, target = (n["node_id"] for n in nodes)
    # Seed only the existing static-site placement; all transfer and activation
    # operations below go through the public API and real node workers.
    call("GET", "/v1/mobility/placements")
    now = "2026-01-01T00:00:00Z"
    with sqlite3.connect(db, timeout=10) as conn:
        conn.execute("INSERT INTO websites VALUES (?, ?, ?, 'active', NULL, ?, ?, ?, NULL, ?)",
                     (site, "s49.example.test", json.dumps({"kind": "static", "document_root": str(root / "old")}),
                      now, now, str(uuid.uuid4()), tenant))
        conn.execute("""INSERT INTO workload_placements
                     (placement_id,tenant_id,site_id,domain,node_id,unix_user,created_at,updated_at)
                     VALUES (?,?,?,?,?,?,?,?)""",
                     (str(uuid.uuid4()), tenant, site, "s49.example.test", source, "fixture", now, now))
    relay_config = {"tenant_id": tenant, "site_id": site,
                    "endpoint": os.environ["FP_S49_RELAY_ENDPOINT"], "bucket": "fp-s49-relay",
                    "region": "us-east-1", "access_key": os.environ["FP_S49_RELAY_ACCESS"],
                    "secret_key": os.environ["FP_S49_RELAY_SECRET"], "signing_key_hex": secrets.token_hex(32)}
    for _ in range(60):
        try:
            urllib.request.urlopen(os.environ["FP_S49_RELAY_ENDPOINT"] + "/minio/health/ready", timeout=1).close()
            break
        except (urllib.error.URLError, TimeoutError):
            time.sleep(1)
    else:
        raise RuntimeError("MinIO startup timed out")
    subprocess.run(["python3", "/bucket.py"], check=True, timeout=20)
    for node in nodes:
        node_id = node["node_id"]
        inventory = {"sites": [{"tenant_id": tenant, "site_id": site, "node_id": node_id,
                      "snapshot_root": str(root / "source") if node_id == source else None,
                      "staging_root": str(root / ("source-journal" if node_id == source else "staging"))}]}
        agent_env = {**os.environ, "FUSIONPANEL_AGENT_MODE": "http", "FUSIONPANEL_API_URL": base,
                     "FUSIONPANEL_NODE_ID": node_id, "FUSIONPANEL_NODE_TOKEN": node["token"],
                     "FUSIONPANEL_TRANSFER_INVENTORY": config(node_id + "-inventory.json", inventory),
                     "FUSIONPANEL_TRANSFER_RELAY_CONFIG": config(node_id + "-relay.json", relay_config)}
        if node_id == target:
            agent_env["FUSIONPANEL_TRANSFER_CUTOVER_CONFIG"] = config("cutover.json", {
                "tenant_id": tenant, "site_id": site, "node_id": target, "static_only": True,
                "live_link": str(root / "live"), "release_root": str(root / "releases"),
                "probe_url": "http://127.0.0.1:18081/health.txt", "probe_file": "health.txt"})
        children.append(subprocess.Popen(["fusionpanel-agent"], env=agent_env,
                                         stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL))
    assert probe() == b"old content"
    bad = str(uuid.uuid4())
    bad_import = relay(bad)
    path = "/v1/mobility/cutover/" + site
    denied = {"transfer_id": bad, "target_node_id": target, "import_job_id": bad_import,
              "operation_id": str(uuid.uuid4()), "action": "activate"}
    call("POST", path, denied, tenant_id=foreign, expect="client_error")
    cutover(bad, bad_import, "activate", "failed")
    assert (root / "live").readlink() == root / "old"
    assert probe() == b"old content" and (root / "source/health.txt").read_bytes() == b"bad release"
    (root / "source/health.txt").write_bytes(b"new release")
    good = str(uuid.uuid4())
    good_import = relay(good)
    call("POST", path, {**denied, "transfer_id": good}, expect="client_error")
    cutover(good, good_import, "activate", "succeeded")
    assert probe() == b"new release"
    cutover(good, good_import, "rollback", "succeeded")
    assert probe() == b"old content" and (root / "live").readlink() == root / "old"
    assert (root / "source/health.txt").read_bytes() == b"new release"
    placements = call("GET", "/v1/mobility/placements")["placements"]
    assert placements[0]["node_id"] == source
    print("S49 real relay, failed probe rollback, local activation and explicit rollback verified")
finally:
    for child in reversed(children):
        child.terminate()
    for child in reversed(children):
        try:
            child.wait(timeout=5)
        except subprocess.TimeoutExpired:
            child.kill()
            child.wait()
    server.shutdown()
    server.server_close()
