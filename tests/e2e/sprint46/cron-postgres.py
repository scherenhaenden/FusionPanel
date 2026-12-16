#!/usr/bin/env python3
"""Exercise persisted cron cutover and the real API against isolated TLS PostgreSQL."""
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

ROOT = Path(__file__).resolve().parents[3]


def main():
    binaries = Path(os.environ["CARGO_TARGET_DIR"]) / "debug"
    subprocess.run(["cargo", "build", "--locked", "-p", "fusionpanel-api", "-p", "fusionpanel-cli",
                    "--bin", "fusionpanel-api", "--bin", "fusionpanel-control-replica"],
                   cwd=ROOT, timeout=1200, check=True)
    with tempfile.TemporaryDirectory(prefix="fp-s46-cron-") as tmp:
        root = Path(tmp)
        db = root / "panel.sqlite"
        tenant = str(uuid.uuid4())
        processes, logs = [], []
        base = {k: v for k, v in os.environ.items() if not k.startswith("FUSIONPANEL_")}
        base.update(FUSIONPANEL_ADMIN_TOKEN="fixture-admin", FUSIONPANEL_DATABASE_URL=str(db))
        def stop(proc):
            if proc.poll() is None:
                proc.terminate()
                try:
                    proc.wait(timeout=10)
                except subprocess.TimeoutExpired:
                    proc.kill()
                    proc.wait(timeout=5)
        def request(port, path, body=None, key=None, token="fixture-admin", owner=tenant, method=None):
            headers = {"Authorization": "Bearer " + token, "Content-Type": "application/json",
                       "X-FusionPanel-Tenant-ID": owner}
            if key:
                headers["Idempotency-Key"] = key
            req = urllib.request.Request(f"http://127.0.0.1:{port}{path}",
                data=None if body is None else json.dumps(body).encode(), headers=headers, method=method)
            try:
                with urllib.request.urlopen(req, timeout=10) as response:
                    data = response.read()
                    return response.status, json.loads(data) if data else None
            except urllib.error.HTTPError as error:
                return error.code, None
        def start(env, name):
            with socket.socket() as sock:
                sock.bind(("127.0.0.1", 0))
                port = sock.getsockname()[1]
            log = (root / (name + ".log")).open("w+")
            logs.append(log)
            proc = subprocess.Popen([str(binaries / "fusionpanel-api")],
                env=dict(env, FUSIONPANEL_LISTEN=f"127.0.0.1:{port}"), stdout=log, stderr=log)
            processes.append(proc)
            for _ in range(160):
                if proc.poll() is not None:
                    raise RuntimeError("API exited before startup")
                try:
                    if request(port, "/v1/health")[0] == 200:
                        return proc, port
                except OSError:
                    pass
                time.sleep(0.25)
            raise RuntimeError("API startup timed out")
        try:
            seed, _ = start(base, "seed")
            stop(seed)
            with sqlite3.connect(db) as conn:
                conn.execute("INSERT INTO resources VALUES(?,?,?,1,?,NULL)",
                             (str(uuid.uuid4()), tenant, '"PlatformManaged"', '{}'))
            seed, port = start(base, "before")
            body = {"name": "fixture", "schedule": "* * * * *", "command": "echo ok", "enabled": True}
            status, created = request(port, "/v1/cron", body, key="before-cutover")
            assert status == 202, (status, created)
            cron_id, job_id = created["cron_job"]["id"], created["job"]["id"]
            stop(seed)
            dsn, ca = os.environ["FP_S46_IDENTITY_PG_DSN"], os.environ["FP_S46_IDENTITY_PG_CA"]
            cli_env = dict(base, FUSIONPANEL_POSTGRES_DSN=dsn)
            command = [str(binaries / "fusionpanel-control-replica"), "--sqlite", str(db), "--ca-der", ca,
                       "activate-cron", "--confirm-cron-cutover"]
            with sqlite3.connect(db) as conn:
                saved = conn.execute("SELECT snapshot FROM cron_operations").fetchone()[0]
                conn.execute("UPDATE cron_operations SET snapshot='invalid'")
            failed = subprocess.run(command, env=cli_env, timeout=60, capture_output=True)
            assert failed.returncode != 0
            with sqlite3.connect(db) as conn:
                conn.execute("UPDATE cron_operations SET snapshot=?", (saved,))
                conn.execute("UPDATE cron_jobs SET name=name")
            result = subprocess.check_output(command, env=cli_env, text=True, timeout=60)
            source = next(part.split("=", 1)[1] for part in result.split() if part.startswith("source="))
            with sqlite3.connect(db) as conn:
                try:
                    conn.execute("UPDATE cron_jobs SET name='forbidden'")
                    raise AssertionError("SQLite fence allowed a write")
                except sqlite3.IntegrityError:
                    pass
            # Missing configuration after cutover must refuse startup.
            rejected = subprocess.run([str(binaries / "fusionpanel-api")],
                env=dict(base, FUSIONPANEL_LISTEN="127.0.0.1:0"), timeout=15, capture_output=True)
            assert rejected.returncode != 0
            pg_env = dict(base, FUSIONPANEL_POSTGRES_CRON="1", FUSIONPANEL_CRON_POSTGRES_DSN=dsn,
                          FUSIONPANEL_CRON_POSTGRES_SOURCE_ID=source, FUSIONPANEL_CRON_POSTGRES_CA_DER=ca)
            server, port = start(pg_env, "after")
            status, listed = request(port, "/v1/cron")
            assert status == 200 and listed["cron_jobs"][0]["id"] == cron_id
            status, replay = request(port, "/v1/cron", body, key="before-cutover")
            assert status == 202 and replay["job"]["id"] == job_id
            assert request(port, "/v1/cron", dict(body, command="echo changed"), key="before-cutover")[0] == 409
            status, node = request(port, "/v1/nodes/register", {"name": "cron-fixture"})
            assert status == 201
            status, claim = request(port, "/v1/jobs/claim", {"node_id": node["node_id"]}, token=node["token"])
            assert status == 200 and claim["job"]["id"] == job_id
            status, _ = request(port, f"/v1/jobs/{job_id}/complete", {"node_id": node["node_id"], "state": "succeeded"}, token=node["token"])
            assert status == 204
            assert request(port, "/v1/cron")[1]["cron_jobs"][0]["state"] == "ready"
            status, run = request(port, f"/v1/cron/{cron_id}/run", {}, key="run-after")
            assert status == 202
            status, claim = request(port, "/v1/jobs/claim", {"node_id": node["node_id"]}, token=node["token"])
            assert status == 200 and claim["job"]["id"] == run["job"]["id"]
            status, _ = request(port, f'/v1/jobs/{run["job"]["id"]}/complete', {"node_id": node["node_id"], "state": "succeeded"}, token=node["token"])
            assert status == 204
            assert request(port, "/v1/cron")[1]["cron_jobs"][0]["last_run_status"] == "succeeded"
            stop(server)
            server, port = start(pg_env, "reopened")
            assert request(port, "/v1/cron")[1]["cron_jobs"][0]["state"] == "ready"
            assert request(port, f"/v1/cron/{cron_id}", key="delete-after", method="DELETE")[0] == 202
            assert request(port, "/v1/cron")[1]["cron_jobs"][0]["state"] == "deleting"
            with sqlite3.connect(db) as conn:
                assert conn.execute("SELECT state FROM cron_jobs WHERE cron_id=?", (cron_id,)).fetchone()[0] == "provisioning"
            print("PASS: real cron migration, rejected corrupt source, fence, API replay, completion and restart")
        except Exception:
            for log in logs:
                log.flush()
                log.seek(0)
                print(Path(log.name).name + ":\n" + log.read()[-4000:], file=sys.stderr)
            raise
        finally:
            for proc in reversed(processes):
                stop(proc)
            for log in logs:
                log.close()


if __name__ == "__main__":
    main()
