#!/usr/bin/env python3
"""Run only in the disposable Ubuntu guest created by run.sh."""
import hashlib
import hmac
import http.server
import json
import os
import secrets
import socket
import ssl
import subprocess
import threading
import time
import urllib.error
import urllib.parse
import urllib.request
import uuid
from pathlib import Path

payload = Path("/mnt/fp")
root = Path("/var/lib/fpfixture")
root.mkdir(mode=0o755)
children = []
spans = []
span_lock = threading.Lock()

def run(args, **kw):
    try:
        return subprocess.check_output(args, text=True, stderr=subprocess.DEVNULL, timeout=180, **kw).strip()
    except subprocess.SubprocessError:
        raise RuntimeError("fixture command failed") from None

def wait(label, predicate, seconds=300):
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        try:
            if predicate():
                return
        except (OSError, RuntimeError, ValueError):
            pass
        time.sleep(2)
    raise RuntimeError(label + " timed out")

def start(binary, env):
    child = subprocess.Popen([str(binary)], env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    children.append(child)
    return child

def free_port():
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]

class Git(http.server.BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass
    def handle_git(self):
        url = urllib.parse.urlsplit(self.path)
        if not url.path.startswith("/fixture.git/"):
            self.send_error(404)
            return
        size = int(self.headers.get("Content-Length", "0"))
        if size > 1_048_576:
            self.send_error(413)
            return
        env = dict(os.environ, GIT_PROJECT_ROOT=str(root), GIT_HTTP_EXPORT_ALL="1",
            PATH_INFO=url.path, QUERY_STRING=url.query, REQUEST_METHOD=self.command,
            CONTENT_TYPE=self.headers.get("Content-Type", ""), CONTENT_LENGTH=str(size),
            REMOTE_ADDR="127.0.0.1", GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL="/dev/null")
        result = subprocess.run(["git", "http-backend"], input=self.rfile.read(size),
            capture_output=True, env=env, timeout=60, check=True)
        headers, body = result.stdout.split(b"\r\n\r\n", 1)
        fields = [line.decode().split(":", 1) for line in headers.split(b"\r\n")]
        status = next((int(v.strip().split()[0]) for k, v in fields if k.lower() == "status"), 200)
        self.send_response(status)
        for k, v in fields:
            if k.lower() not in ("status", "content-length"):
                self.send_header(k, v.strip())
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)
    do_GET = handle_git
    do_POST = handle_git

class Collector(http.server.BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass
    def do_POST(self):
        size = int(self.headers.get("Content-Length", "0"))
        if self.path != "/v1/traces" or size > 65536:
            self.send_error(400)
            return
        body = json.loads(self.rfile.read(size))
        with span_lock:
            spans.append((self.headers.get("traceparent"), body))
        self.send_response(200)
        self.send_header("Content-Length", "2")
        self.end_headers()
        self.wfile.write(b"{}")

source = root / "source"
source.mkdir()
(source / "Containerfile").write_text('FROM scratch\nCOPY service /service\nENTRYPOINT ["/service"]\n')
run(["install", "-m", "755", str(payload / "service"), str(source / "service")])
run(["git", "init", "-q", "-b", "main", str(source)])
run(["git", "-C", str(source), "add", "."])
run(["git", "-C", str(source), "-c", "user.name=Fixture", "-c", "user.email=fixture@example.invalid",
     "commit", "-qm", "fixture"])
revision = run(["git", "-C", str(source), "rev-parse", "HEAD"])
run(["git", "clone", "-q", "--bare", str(source), str(root / "fixture.git")])
cert, key = str(root / "cert.crt"), str(root / "key.pem")
run(["openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "1",
     "-subj", "/CN=FP fixture", "-addext", "subjectAltName=IP:127.0.0.1",
     "-addext", "basicConstraints=critical,CA:TRUE", "-keyout", key, "-out", cert])
run(["install", "-m", "644", cert, "/usr/local/share/ca-certificates/fp-fixture.crt"])
run(["update-ca-certificates"])
git = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Git)
tls = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
tls.load_cert_chain(cert, key)
git.socket = tls.wrap_socket(git.socket, server_side=True)
collector = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Collector)
for server in (git, collector):
    threading.Thread(target=server.serve_forever, daemon=True).start()

admin, secret = secrets.token_hex(32), secrets.token_hex(32)
db = str(root / "panel.sqlite")
boot = json.loads(run([str(payload / "fusionpanel-cli"), "--json", "bootstrap", "operator",
    "--database-url", db, "--username", "fixture-admin"]))
base = "http://127.0.0.1:8080"
env = dict(os.environ, FUSIONPANEL_ADMIN_TOKEN=admin, FUSIONPANEL_DATABASE_URL=db,
    FUSIONPANEL_LISTEN="127.0.0.1:8080", FUSIONPANEL_WEBHOOK_ENCRYPTION_KEY=secrets.token_hex(32))
api = start(payload / "fusionpanel-api", env)

def request(method, path, body=None, expected=200, extra=None):
    headers = {"Authorization": "Bearer " + admin, "X-FusionPanel-Tenant-ID": boot["tenant_id"],
        "Content-Type": "application/json", **(extra or {})}
    req = urllib.request.Request(base + path, method=method, headers=headers,
        data=None if body is None else json.dumps(body, separators=(",", ":")).encode())
    with urllib.request.urlopen(req, timeout=30) as resp:
        if resp.status != expected:
            raise RuntimeError("unexpected API status")
        raw = resp.read()
        return json.loads(raw) if raw else None

try:
    wait("API", lambda: request("GET", "/v1/health")["status"] == "ok", 120)
    node = request("POST", "/v1/nodes/register", {"name": "fixture-node"}, 201)
    url = f"https://127.0.0.1:{git.server_port}/fixture.git"
    target = request("POST", "/v1/cicd/targets", {"name": "fixture", "repo_url": url,
        "branch": "main", "provider": "github", "build_system": "podman-dockerfile",
        "language": "static", "domain": "preview.example.test", "webhook_secret": secret,
        "auto_deploy": True}, 201)["target"]
    scratch = Path("/var/lib/fpb")
    run(["install", "-d", "-m", "700", "-o", "fpbuild", "-g", "fpbuild", str(scratch)])
    inventory = Path("/etc/fusionpanel/build.json")
    inventory.parent.mkdir(mode=0o755, exist_ok=True)
    port = free_port()
    inventory.write_text(json.dumps({"node_id": node["node_id"], "projects": [{
        "tenant_id": boot["tenant_id"], "project_id": target["id"], "git_url": url,
        "flavor": "podman-dockerfile", "builder": None, "scratch": str(scratch),
        "build_user": "fpbuild", "compose_file": None, "preview_service": None,
        "podman_preview": {"host_port": port, "container_port": 8080}}]}))
    inventory.chmod(0o600)
    agent_env = {"PATH": "/usr/sbin:/usr/bin:/sbin:/bin", "HOME": "/root",
        "FUSIONPANEL_AGENT_MODE": "http", "FUSIONPANEL_API_URL": base,
        "FUSIONPANEL_NODE_ID": node["node_id"], "FUSIONPANEL_NODE_TOKEN": node["token"],
        "FUSIONPANEL_BUILD_INVENTORY": str(inventory),
        "FUSIONPANEL_OTLP_ENDPOINT": f"http://127.0.0.1:{collector.server_port}"}
    agent = start(payload / "fusionpanel-agent", agent_env)
    request("POST", "/v1/nodes/" + node["node_id"] + "/tenant", {"tenant_id": boot["tenant_id"]})
    request("POST", "/v1/cicd/targets/" + target["id"] + "/webhook-binding", {"node_id": node["node_id"]})
    body = {"after": revision, "ref": "refs/heads/main", "pr_number": 42, "create_preview": True}
    raw = json.dumps(body, separators=(",", ":")).encode()
    signature = "sha256=" + hmac.new(secret.encode(), raw, hashlib.sha256).hexdigest()
    trace = "00-12345678901234567890123456789012-1234567890123456-01"
    result = request("POST", "/v1/cicd/webhooks/" + target["id"], body, 202,
        {"X-Hub-Signature-256": signature, "traceparent": trace})
    def completed():
        job = request("GET", "/v1/jobs/" + result["job_id"])["job"]
        if job["state"] == "failed":
            raise SystemExit("FP_S43_VM_BUILD_FAILED")
        return job["state"] == "succeeded"
    wait("protected build", completed, 900)
    def preview():
        with urllib.request.urlopen(f"http://127.0.0.1:{port}", timeout=5) as response:
            return response.read() == b"podman-preview"
    wait("HTTP preview", preview, 120)
    def traced():
        with span_lock:
            return any(s["traceId"] == "12345678901234567890123456789012"
                and s["parentSpanId"] == "1234567890123456" and s["name"] == "build.host"
                for _, body in spans for r in body["resourceSpans"]
                for scope in r["scopeSpans"] for s in scope["spans"])
    wait("OTLP trace", traced, 60)
    cleanup = request("DELETE", "/v1/cicd/previews/" + result["request_id"])
    if cleanup["status"] != "cleanup_pending":
        raise RuntimeError("unexpected cleanup state")
    def removed():
        previews = request("GET", "/v1/cicd/previews")["previews"]
        return any(p["id"] == result["request_id"] and p["status"] == "cleaned_up" for p in previews)
    wait("preview cleanup", removed, 300)
    try:
        urllib.request.urlopen(f"http://127.0.0.1:{port}", timeout=3).close()
        raise RuntimeError("preview still listening")
    except urllib.error.URLError:
        pass
    print("FP_S43_VM_PASS signed webhook, protected rootless build, HTTP preview, OTLP and cleanup", flush=True)
finally:
    for child in reversed(children):
        child.terminate()
        try:
            child.wait(timeout=10)
        except subprocess.TimeoutExpired:
            child.kill()
            child.wait()
    git.shutdown()
    collector.shutdown()
