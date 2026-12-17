#!/usr/bin/env python3
"""Exercise targeted recovery against a real API, agent and Docker daemon."""
import json
import os
from pathlib import Path
import socket
import sqlite3
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.request
import uuid


def free_port():
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        return sock.getsockname()[1]


def main():
    assert os.environ.get("GITHUB_ACTIONS") == "true"
    assert os.environ.get("RUNNER_ENVIRONMENT") == "github-hosted"
    api, agent, image = sys.argv[1:4]
    tenant, admin, name = (str(uuid.uuid4()) for _ in range(3))
    name = "fp-s48-" + name[:12]
    port = free_port()
    base = f"http://127.0.0.1:{port}"
    processes = []
    node_id = None

    def docker(*args):
        return subprocess.check_output(["docker", *args], text=True, timeout=30).strip()

    def inspect():
        return json.loads(docker("inspect", name))[0]

    def wait(fn, seconds=90):
        deadline = time.monotonic() + seconds
        while time.monotonic() < deadline:
            try:
                result = fn()
                if result:
                    return result
            except (OSError, sqlite3.Error):
                pass
            time.sleep(0.5)
        raise TimeoutError("fixture readiness or job timed out")

    def request(method, path, body=None, key=None, credential=admin):
        headers = {"Authorization": "Bearer " + credential,
                   "X-FusionPanel-Tenant-ID": tenant, "Content-Type": "application/json"}
        if key:
            headers["Idempotency-Key"] = key
        req = urllib.request.Request(base + path, method=method, headers=headers,
            data=None if body is None else json.dumps(body).encode())
        try:
            with urllib.request.urlopen(req, timeout=10) as response:
                return response.status, json.load(response)
        except urllib.error.HTTPError as error:
            return error.code, None

    def expect(status, method, path, body=None, key=None, credential=admin):
        code, result = request(method, path, body, key, credential)
        assert code == status, f"{method} {path}: expected {status}, got {code}"
        return result

    with tempfile.TemporaryDirectory(prefix="s48-recovery-") as directory:
        root = Path(directory)
        db = root / "panel.sqlite"
        env = dict(os.environ, FUSIONPANEL_ADMIN_TOKEN=admin,
                   FUSIONPANEL_LISTEN=f"127.0.0.1:{port}",
                   FUSIONPANEL_DATABASE_URL=str(db), FUSIONPANEL_COOKIE_SECURE="false")
        with (root / "services.log").open("w+") as logs:
            def spawn(args, child_env):
                p = subprocess.Popen(args, env=child_env, stdout=logs, stderr=logs)
                processes.append(p)
                return p

            def stop(p):
                if p.poll() is None:
                    p.terminate()
                    try:
                        p.wait(timeout=10)
                    except subprocess.TimeoutExpired:
                        p.kill()
                        p.wait()

            try:
                spawn([api], env)
                wait(lambda: request("GET", "/v1/health")[0] == 200)
                with sqlite3.connect(db) as conn:
                    conn.execute("INSERT INTO resources VALUES(?,?,?,1,?,NULL)",
                                 (str(uuid.uuid4()), tenant, '"PlatformManaged"', '{}'))
                primary = expect(201, "POST", "/v1/nodes/register", {"name": "s48-primary"})
                other = expect(201, "POST", "/v1/nodes/register", {"name": "s48-other"})
                node_id = primary["node_id"]

                def start_agent():
                    child = {k: v for k, v in env.items() if k != "FUSIONPANEL_ADMIN_TOKEN"}
                    child.update(FUSIONPANEL_AGENT_MODE="http", FUSIONPANEL_API_URL=base,
                        FUSIONPANEL_NODE_ID=node_id, FUSIONPANEL_NODE_TOKEN=primary["token"])
                    return spawn([agent], child)

                def job_done(job_id):
                    def check():
                        job = expect(200, "GET", f"/v1/jobs/{job_id}")["job"]
                        assert job["state"] not in ("failed", "cancelled"), "agent job failed"
                        if job["state"] == "succeeded":
                            assert job["worker_id"] == node_id
                            return True
                        return False
                    wait(check)

                result = expect(202, "POST", "/v1/containers",
                    {"name": name, "image": image, "node_id": node_id,
                     "command": ["sleep", "300"]}, str(uuid.uuid4()))
                container_id = result["container"]["id"]
                agent_proc = start_agent()
                job_done(result["job"]["id"])
                info = inspect()
                assert info["State"]["Running"]
                labels = info["Config"]["Labels"]
                assert labels["fusionpanel.node_id"] == node_id
                assert labels["fusionpanel.tenant_id"] == tenant
                before = info["State"]["StartedAt"]
                stop(agent_proc)
                check = expect(201, "POST", "/v1/telemetry/checks",
                    {"name": "s48-outage", "kind": "tcp", "host": "127.0.0.1",
                     "port": free_port(), "failure_threshold": 1,
                     "recovery_container_id": container_id})
                result = expect(200, "POST", f"/v1/telemetry/checks/{check['check']['id']}/run")
                assert not result["success"] and result["recovery_triggered"]
                with sqlite3.connect(db) as conn:
                    rows = conn.execute("""SELECT id,target_node FROM jobs
                        WHERE json_extract(payload,'$.operation')='container.restart'""").fetchall()
                assert len(rows) == 1 and rows[0][1] == node_id, "restart not targeted"
                claim = expect(200, "POST", "/v1/jobs/claim", {"node_id": other["node_id"]},
                               credential=other["token"])
                assert claim["job"] is None, "foreign node claimed recovery"
                agent_proc = start_agent()
                job_done(rows[0][0])
                info = inspect()
                assert info["State"]["Running"] and info["State"]["StartedAt"] != before
                stop(agent_proc)

                # A previously valid check cannot recover after its node is disabled.
                pending = expect(201, "POST", "/v1/telemetry/checks",
                    {"name": "disabled-node", "kind": "tcp", "host": "127.0.0.1",
                     "port": free_port(), "failure_threshold": 1,
                     "recovery_container_id": container_id})
                expect(200, "POST", f"/v1/nodes/{node_id}/eligibility", {"eligible": False})
                result = expect(200, "POST", f"/v1/telemetry/checks/{pending['check']['id']}/run")
                assert not result["success"] and not result["recovery_triggered"]

                # Legacy unbound containers and checks must not schedule recovery.
                unbound = expect(202, "POST", "/v1/containers",
                    {"name": name + "-legacy", "image": image}, str(uuid.uuid4()))["container"]["id"]
                expect(409, "POST", "/v1/telemetry/checks",
                    {"name": "unbound", "kind": "tcp", "host": "127.0.0.1",
                     "port": free_port(), "failure_threshold": 1, "recovery_container_id": unbound})
                legacy_check = str(uuid.uuid4())
                with sqlite3.connect(db) as conn:
                    conn.execute("""INSERT INTO network_checks
                        (id,tenant_id,name,kind,host,port,interval_seconds,timeout_millis,
                         failure_threshold,recovery_container_id,recovery_cooldown_secs,
                         show_on_status_page,created_at)
                        VALUES (?,?,?,'tcp','127.0.0.1',?,60,1000,1,?,300,0,'now')""",
                        (legacy_check, tenant, "legacy", free_port(), unbound))
                result = expect(200, "POST", f"/v1/telemetry/checks/{legacy_check}/run")
                assert not result["success"] and not result["recovery_triggered"]
                with sqlite3.connect(db) as conn:
                    count = conn.execute("""SELECT count(*) FROM jobs
                        WHERE json_extract(payload,'$.operation')='container.restart'""").fetchone()[0]
                assert count == 1
                print("Real Docker restart, target fencing and legacy unbound rejection passed")
            finally:
                for p in reversed(processes):
                    stop(p)
                # Remove only the container with this run's exact ownership labels.
                try:
                    info = inspect()
                    labels = info["Config"]["Labels"] or {}
                    if (node_id and labels.get("fusionpanel.managed") == "true"
                            and labels.get("fusionpanel.node_id") == node_id
                            and labels.get("fusionpanel.tenant_id") == tenant
                            and labels.get("fusionpanel.container_id") == name):
                        docker("rm", "-f", "-v", name)
                except subprocess.CalledProcessError:
                    pass


if __name__ == "__main__":
    main()
