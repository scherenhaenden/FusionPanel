#!/usr/bin/env python3
"""Hosted-only HTTP worker interruption and lease-fencing qualification."""
import datetime
import http.client
import http.server
import json
import os
from pathlib import Path
import secrets
import select
import socket
import sqlite3
import subprocess
import sys
import tempfile
import threading
import time


def request(port, method, path, body=None, token=None):
    conn = http.client.HTTPConnection("127.0.0.1", port, timeout=5)
    headers = {"Content-Type": "application/json"}
    if token:
        headers["Authorization"] = "Bearer " + token
    data = json.dumps(body) if body is not None else None
    try:
        conn.request(method, path, data, headers)
        response = conn.getresponse()
        raw = response.read(1_048_577)
        if len(raw) > 1_048_576:
            raise RuntimeError("oversized fixture response")
        return response.status, json.loads(raw) if raw else None
    finally:
        conn.close()


def stop(child):
    if child is None or child.poll() is not None:
        return
    child.terminate()
    try:
        child.wait(timeout=5)
    except subprocess.TimeoutExpired:
        child.kill()
        child.wait(timeout=5)


def claim_worker():
    port = int(os.environ["FP_FIXTURE_API_PORT"])
    node = os.environ["FP_FIXTURE_NODE"]
    token = os.environ["FP_FIXTURE_TOKEN"]
    status, value = request(port, "POST", "/v1/jobs/claim", {"node_id": node}, token)
    if status != 200 or not value.get("job"):
        raise RuntimeError("initial worker could not claim")
    job = value["job"]
    print(json.dumps({"id": job["id"], "claim_epoch": job["claim_epoch"]}), flush=True)
    time.sleep(60)


def main():
    if os.environ.get("GITHUB_ACTIONS") != "true" or os.environ.get("RUNNER_ENVIRONMENT") != "github-hosted":
        raise SystemExit("A disposable hosted runner is required")
    if os.getuid() == 0:
        raise SystemExit("A non-root runner is required")
    if sys.argv[1:] == ["--claim-worker"]:
        claim_worker()
        return
    api = Path(os.environ["FP_API_BINARY"]).resolve(strict=True)
    agent = Path(os.environ["FP_AGENT_BINARY"]).resolve(strict=True)
    env = {k: v for k, v in os.environ.items()
           if not k.startswith(("FUSIONPANEL_", "FP_FIXTURE_"))}
    env["NO_PROXY"] = "127.0.0.1,localhost"
    admin = secrets.token_hex(32)
    with tempfile.TemporaryDirectory(prefix="fp-s42-worker-") as directory:
        root = Path(directory).resolve()
        db = root / "panel.sqlite"
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            port = sock.getsockname()[1]
        api_env = dict(env, FUSIONPANEL_ADMIN_TOKEN=admin, FUSIONPANEL_DATABASE_URL=str(db),
                       FUSIONPANEL_LISTEN=f"127.0.0.1:{port}")
        server = subprocess.Popen([api], env=api_env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        interrupted = real_agent = relay = thread = None
        release = threading.Event()
        completion_seen = threading.Event()
        claims = []
        completions = []
        try:
            deadline = time.monotonic() + 20
            while time.monotonic() < deadline:
                if server.poll() is not None:
                    raise RuntimeError("API exited during startup")
                try:
                    if request(port, "GET", "/v1/health")[0] == 200:
                        break
                except OSError:
                    pass
                time.sleep(0.1)
            else:
                raise RuntimeError("API readiness timeout")
            status, registration = request(port, "POST", "/v1/nodes/register",
                                           {"name": "recovery-fixture"}, admin)
            assert status == 201
            node, token = registration["node_id"], registration["token"]
            conn = http.client.HTTPConnection("127.0.0.1", port, timeout=5)
            try:
                conn.request("POST", "/v1/jobs", json.dumps({"operation": "system.info", "payload": {}}),
                             {"Content-Type": "application/json", "Authorization": "Bearer " + admin,
                              "Idempotency-Key": "worker-recovery-fixture"})
                response = conn.getresponse()
                assert response.status == 201
                job_id = json.loads(response.read())["job"]["id"]
            finally:
                conn.close()
            worker_env = dict(env, FP_FIXTURE_API_PORT=str(port), FP_FIXTURE_NODE=node, FP_FIXTURE_TOKEN=token)
            interrupted = subprocess.Popen([sys.executable, __file__, "--claim-worker"], env=worker_env,
                                           stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
            if not select.select([interrupted.stdout], [], [], 10)[0]:
                raise RuntimeError("initial worker claim timeout")
            claimed = json.loads(interrupted.stdout.readline())
            assert claimed == {"id": job_id, "claim_epoch": 1}
            interrupted.kill()
            interrupted.wait(timeout=5)
            assert interrupted.returncode != 0
            status, claim = request(port, "POST", "/v1/jobs/claim", {"node_id": node}, token)
            assert status == 200 and claim["job"] is None
            # Only the disposable SQLite file is edited. Simulate lease expiry
            # without changing clocks or waiting for the production timeout.
            assert db.is_file() and db.parent == root and not db.is_symlink()
            expired = (datetime.datetime.now(datetime.timezone.utc) -
                       datetime.timedelta(hours=1)).isoformat()
            with sqlite3.connect(db, timeout=5) as sql:
                changed = sql.execute(
                    "UPDATE jobs SET updated_at=? WHERE id=? AND state='running' AND claim_epoch=1",
                    (expired, job_id)).rowcount
                assert changed == 1

            class Relay(http.server.BaseHTTPRequestHandler):
                def log_message(self, *_):
                    pass

                def do_POST(self):
                    if not self.path.startswith("/v1/") or len(self.path) > 256:
                        self.send_error(404)
                        return
                    size = int(self.headers.get("Content-Length", "0"))
                    if size < 0 or size > 65536:
                        self.send_error(413)
                        return
                    body = self.rfile.read(size)
                    if self.path == f"/v1/jobs/{job_id}/complete":
                        completions.append(json.loads(body))
                        completion_seen.set()
                        if not release.wait(7):
                            self.send_error(504)
                            return
                    upstream = http.client.HTTPConnection("127.0.0.1", port, timeout=5)
                    try:
                        headers = {"Content-Type": "application/json"}
                        if self.headers.get("Authorization"):
                            headers["Authorization"] = self.headers["Authorization"]
                        upstream.request("POST", self.path, body, headers)
                        reply = upstream.getresponse()
                        data = reply.read(1_048_577)
                        if len(data) > 1_048_576:
                            raise RuntimeError("oversized upstream response")
                        if self.path == "/v1/jobs/claim" and reply.status == 200:
                            job = json.loads(data).get("job")
                            if job:
                                claims.append((job["id"], job["claim_epoch"]))
                        self.send_response(reply.status)
                        self.send_header("Content-Length", str(len(data)))
                        self.end_headers()
                        self.wfile.write(data)
                    finally:
                        upstream.close()

            relay = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Relay)
            thread = threading.Thread(target=relay.serve_forever, daemon=True)
            thread.start()
            agent_env = dict(env, FUSIONPANEL_AGENT_MODE="http",
                             FUSIONPANEL_API_URL=f"http://127.0.0.1:{relay.server_port}",
                             FUSIONPANEL_NODE_ID=node, FUSIONPANEL_NODE_TOKEN=token)
            real_agent = subprocess.Popen([agent], env=agent_env, stdout=subprocess.DEVNULL,
                                          stderr=subprocess.DEVNULL)
            if not completion_seen.wait(20):
                raise RuntimeError("recovered agent did not complete")
            assert claims == [(job_id, 2)]
            assert completions[0]["claim_epoch"] == 2 and completions[0]["state"] == "succeeded"
            status, current = request(port, "GET", f"/v1/jobs/{job_id}", token=admin)
            assert status == 200 and current["job"]["state"] == "running"
            assert current["job"]["claim_epoch"] == 2
            for epoch in (1, None):
                stale = {"node_id": node, "state": "succeeded"}
                log = {"node_id": node, "stream": "system", "text": "obsolete fixture"}
                if epoch is not None:
                    stale["claim_epoch"] = epoch
                    log["claim_epoch"] = epoch
                assert request(port, "POST", f"/v1/jobs/{job_id}/complete", stale, token)[0] == 409
                assert request(port, "POST", f"/v1/jobs/{job_id}/logs", log, token)[0] == 409
            release.set()
            deadline = time.monotonic() + 15
            while time.monotonic() < deadline:
                status, current = request(port, "GET", f"/v1/jobs/{job_id}", token=admin)
                assert status == 200
                if current["job"]["state"] == "succeeded":
                    break
                if real_agent.poll() is not None:
                    raise RuntimeError("recovered agent exited")
                time.sleep(0.1)
            else:
                raise RuntimeError("recovered completion was not persisted")
            assert current["job"]["claim_epoch"] == 2
            status, logs = request(port, "GET", f"/v1/jobs/{job_id}/logs", token=admin)
            assert status == 200
            assert len(logs["logs"]) == 1
            metrics = json.loads(logs["logs"][0]["text"])
            assert metrics["operation"] == "system.info" and metrics["memory_available_kb"] > 0
            # A stale terminal retry must not replay completion side effects.
            assert request(port, "POST", f"/v1/jobs/{job_id}/complete",
                           {"node_id": node, "state": "succeeded", "claim_epoch": 1}, token)[0] == 409
            print("PASS: interrupted claim, live lease, epoch 2 recovery, stale completion/log rejection and real system.info")
        finally:
            release.set()
            stop(real_agent)
            stop(interrupted)
            if interrupted is not None and interrupted.stdout:
                interrupted.stdout.close()
            if relay is not None:
                relay.shutdown()
                relay.server_close()
            if thread is not None:
                thread.join(timeout=5)
            stop(server)


if __name__ == "__main__":
    main()
