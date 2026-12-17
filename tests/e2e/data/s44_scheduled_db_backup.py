#!/usr/bin/env python3
"""Hosted-only scheduled backup qualification against real API, agent and PostgreSQL."""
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


def main():
    if os.environ.get("GITHUB_ACTIONS") != "true" or os.environ.get("RUNNER_ENVIRONMENT") != "github-hosted":
        raise SystemExit("Hosted fixture required")
    api, agent = (str(Path(p).resolve()) for p in sys.argv[1:3])
    tenant, foreign = str(uuid.uuid4()), str(uuid.uuid4())
    token = uuid.uuid4().hex + uuid.uuid4().hex
    with tempfile.TemporaryDirectory(prefix="fp-s44-schedule-") as root, \
            tempfile.TemporaryDirectory(prefix="schedule-", dir="/tmp/fusionpanel-backups") as archives:
        db = Path(root) / "panel.sqlite"
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            port = sock.getsockname()[1]
        base = f"http://127.0.0.1:{port}"
        env = dict(os.environ, FUSIONPANEL_ADMIN_TOKEN=token,
                   FUSIONPANEL_LISTEN=f"127.0.0.1:{port}",
                   FUSIONPANEL_DATABASE_URL=str(db), FUSIONPANEL_COOKIE_SECURE="false")
        processes = []
        with (Path(root) / "api.log").open("w+") as api_log, \
                (Path(root) / "agent.log").open("w+") as agent_log:
            try:
                server = subprocess.Popen([api], env=env, stdout=api_log, stderr=api_log)
                processes.append(server)

                def request(statuses, method, path, body=None, key=None, who=tenant, credential=token):
                    headers = {"Authorization": "Bearer " + credential, "X-FusionPanel-Tenant-ID": who,
                               "Content-Type": "application/json"}
                    if key:
                        headers["Idempotency-Key"] = key
                    req = urllib.request.Request(base + path, method=method, headers=headers,
                        data=None if body is None else json.dumps(body).encode())
                    try:
                        with urllib.request.urlopen(req, timeout=15) as response:
                            status, data = response.status, json.load(response)
                    except urllib.error.HTTPError as error:
                        status, data = error.code, error.read().decode(errors="replace")
                    if status not in statuses:
                        raise AssertionError(f"{method} {path}: HTTP {status}")
                    return data

                def wait_for(check, seconds=90):
                    deadline = time.monotonic() + seconds
                    while time.monotonic() < deadline:
                        if server.poll() is not None:
                            raise RuntimeError("API exited")
                        value = check()
                        if value:
                            return value
                        time.sleep(.5)
                    raise TimeoutError("Fixture condition not reached")

                def initialized():
                    try:
                        with sqlite3.connect(db, timeout=2) as conn:
                            if conn.execute("SELECT 1 FROM sqlite_master WHERE name='resources'").fetchone():
                                for tid in (tenant, foreign):
                                    conn.execute("INSERT INTO resources VALUES(?,?,?,1,?,NULL)",
                                                 (str(uuid.uuid4()), tid, '"PlatformManaged"', '{}'))
                                return True
                    except sqlite3.Error:
                        pass
                    return False

                wait_for(initialized)
                primary = request({201}, "POST", "/v1/nodes/register", {"name": "schedule-primary", "scope": "general"})
                other = request({201}, "POST", "/v1/nodes/register", {"name": "schedule-other", "scope": "general"})
                for node, owner in ((primary, tenant), (other, foreign)):
                    request({200}, "POST", f"/v1/nodes/{node['node_id']}/tenant", {"tenant_id": owner})
                agent_env = {k: v for k, v in env.items() if k != "FUSIONPANEL_ADMIN_TOKEN"}
                agent_env.update(FUSIONPANEL_AGENT_MODE="http", FUSIONPANEL_API_URL=base,
                                 FUSIONPANEL_NODE_ID=primary["node_id"], FUSIONPANEL_NODE_TOKEN=primary["token"])

                def start_agent():
                    process = subprocess.Popen([agent], env=agent_env, stdout=agent_log, stderr=agent_log)
                    processes.append(process)
                    return process

                worker = start_agent()

                def wait_job(job_id):
                    def done():
                        if worker.poll() is not None:
                            raise RuntimeError("Agent exited")
                        job = request({200}, "GET", f"/v1/jobs/{job_id}")["job"]
                        if job["state"] in ("failed", "cancelled"):
                            raise AssertionError(f"Job {job_id} failed")
                        return job if job["state"] == "succeeded" else None
                    job = wait_for(done)
                    assert job["worker_id"] == primary["node_id"]

                def sql(name, statement):
                    args = ["psql", "-h", "127.0.0.1", "-p", "5432", "-U", "postgres",
                            "-d", name, "-v", "ON_ERROR_STOP=1", "-t", "-A", "-c", statement]
                    return subprocess.check_output(args, env=dict(env, PGPASSWORD=env["FUSIONPANEL_PG_PASSWORD"]),
                                                   timeout=20).decode().strip()

                dbs = []
                for _ in range(2):
                    name = "fp_" + uuid.uuid4().hex[:12]
                    created = request({202}, "POST", "/v1/databases",
                                      {"name": name, "engine": "postgresql"}, str(uuid.uuid4()))
                    wait_job(created["job"]["id"])
                    ident = created["database"]["id"]
                    wait_for(lambda: request({200}, "GET", f"/v1/databases/{ident}")["database"]["state"] == "ready")
                    request({200}, "PUT", f"/v1/databases/{ident}/node-binding", {"node_id": primary["node_id"]})
                    dbs.append((ident, name))
                sql(dbs[0][1], "CREATE TABLE records (id INT PRIMARY KEY, payload TEXT); INSERT INTO records VALUES (1, 'snapshot');")
                body = {"name": "scheduled", "cron_expr": "0 2 * * *", "timezone": "UTC",
                        "target": {"kind": "database", "database_id": dbs[0][0]},
                        "destination": {"kind": "local", "base_dir": archives}, "retention_count": 3}
                request({400}, "POST", "/v1/backups/schedules", dict(body, timezone="Europe/Berlin"))
                request({400}, "POST", "/v1/backups/schedules", dict(body, overlap_policy="queue"))
                schedule = request({201}, "POST", "/v1/backups/schedules", body)["schedule"]
                assert schedule["bound_node_id"] == primary["node_id"] and not schedule["retention_enforced"]
                sid = schedule["id"]
                request({404}, "POST", f"/v1/backups/schedules/{sid}/trigger", {}, who=foreign)
                worker.terminate()
                worker.wait(timeout=10)
                trigger = f"/v1/backups/schedules/{sid}/trigger"
                first = request({202}, "POST", trigger, {"slot_key": "one"})
                replay = request({200}, "POST", trigger, {"slot_key": "one"})
                assert first["run"]["job_id"] == replay["run"]["job_id"]
                skipped = request({200}, "POST", trigger, {"slot_key": "two"})
                assert skipped["skipped_overlap"] and skipped["run"]["job_id"] is None
                claim = request({200}, "POST", "/v1/jobs/claim", {"node_id": other["node_id"]},
                                credential=other["token"])
                assert claim["job"] is None
                request({400}, "POST", f"/v1/backups/schedules/{sid}/cancel")
                worker = start_agent()
                wait_job(first["run"]["job_id"])
                def finished():
                    runs = request({200}, "GET", f"/v1/backups/schedules/{sid}/runs")["runs"]
                    return next((r for r in runs if r["run_id"] == first["run"]["run_id"] and r["status"] == "succeeded"), None)
                run = wait_for(finished)
                sql(dbs[0][1], "UPDATE records SET payload='changed' WHERE id=1;")
                restore = request({202}, "POST", f"/v1/backups/{run['backup_id']}/restore",
                                  {"target_database_id": dbs[1][0]}, str(uuid.uuid4()))
                wait_job(restore["job"]["id"])
                assert sql(dbs[1][1], "SELECT payload FROM records WHERE id=1;") == "snapshot"
                assert sql(dbs[0][1], "SELECT payload FROM records WHERE id=1;") == "changed"
                automatic = request({201}, "POST", "/v1/backups/schedules", dict(body, cron_expr="* * * * *"))["schedule"]["id"]
                def auto_finished():
                    runs = request({200}, "GET", f"/v1/backups/schedules/{automatic}/runs")["runs"]
                    return next((r for r in runs if r["status"] == "succeeded" and r["slot_key"].startswith("auto:")), None)
                wait_for(auto_finished, 120)
                print("PASS real scheduled PostgreSQL backup, replay, overlap, tenant fencing, restore and automatic due slot")
            finally:
                for process in reversed(processes):
                    if process.poll() is None:
                        process.terminate()
                        try:
                            process.wait(timeout=10)
                        except subprocess.TimeoutExpired:
                            process.kill()
                            process.wait(timeout=5)


if __name__ == "__main__":
    main()
