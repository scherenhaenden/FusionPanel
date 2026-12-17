#!/usr/bin/env python3
"""Hosted-only API/agent database backup qualification using disposable services."""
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
    with tempfile.TemporaryDirectory(prefix="fp-s44-api-") as directory, \
         tempfile.TemporaryDirectory(prefix="fusionpanel-backups-") as archives:
        root = Path(directory)
        db = root / "panel.sqlite"
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            port = sock.getsockname()[1]
        base = f"http://127.0.0.1:{port}"
        env = dict(os.environ, FUSIONPANEL_ADMIN_TOKEN=token,
                   FUSIONPANEL_LISTEN=f"127.0.0.1:{port}", FUSIONPANEL_DATABASE_URL=str(db),
                   FUSIONPANEL_COOKIE_SECURE="false")
        processes = []
        with (root / "api.log").open("w+") as api_log, (root / "agent.log").open("w+") as agent_log:
            try:
                server = subprocess.Popen([api], env=env, stdout=api_log, stderr=api_log)
                processes.append(server)

                def request(method, path, body=None, key=None, who=tenant, credential=token):
                    headers = {"Authorization": "Bearer " + credential, "X-FusionPanel-Tenant-ID": who,
                               "Content-Type": "application/json"}
                    if key is not None:
                        headers["Idempotency-Key"] = key
                    req = urllib.request.Request(base + path, method=method, headers=headers,
                        data=None if body is None else json.dumps(body).encode())
                    try:
                        with urllib.request.urlopen(req, timeout=15) as response:
                            return response.status, json.load(response)
                    except urllib.error.HTTPError as error:
                        raw = error.read()
                        try:
                            return error.code, json.loads(raw)
                        except ValueError:
                            return error.code, raw.decode(errors="replace")

                def expect(statuses, method, path, body=None, key=None, who=tenant, credential=token):
                    status, result = request(method, path, body, key, who, credential)
                    if status not in statuses:
                        raise AssertionError(f"{method} {path}: HTTP {status}: {str(result)[:300]}")
                    return result

                for _ in range(120):
                    if server.poll() is not None:
                        raise RuntimeError("API exited during startup")
                    try:
                        with sqlite3.connect(db, timeout=2) as conn:
                            if conn.execute("SELECT 1 FROM sqlite_master WHERE name='resources'").fetchone():
                                for tid in (tenant, foreign):
                                    conn.execute("INSERT INTO resources VALUES(?,?,?,1,?,NULL)",
                                                 (str(uuid.uuid4()), tid, '"PlatformManaged"', '{}'))
                                break
                    except sqlite3.Error:
                        pass
                    time.sleep(.25)
                else:
                    raise RuntimeError("API database did not initialize")

                def register(name, owner):
                    node = expect({201}, "POST", "/v1/nodes/register", {"name": name, "scope": "general"})
                    expect({200}, "POST", f"/v1/nodes/{node['node_id']}/tenant", {"tenant_id": owner})
                    return node

                primary = register("s44-primary", tenant)
                other = register("s44-other", foreign)
                agent_env = {k: v for k, v in env.items() if k != "FUSIONPANEL_ADMIN_TOKEN"}
                agent_env.update(FUSIONPANEL_AGENT_MODE="http", FUSIONPANEL_API_URL=base,
                                 FUSIONPANEL_NODE_ID=primary["node_id"], FUSIONPANEL_NODE_TOKEN=primary["token"])
                worker = subprocess.Popen([agent], env=agent_env, stdout=agent_log, stderr=agent_log)
                processes.append(worker)

                def wait_job(job_id):
                    deadline = time.monotonic() + 90
                    while time.monotonic() < deadline:
                        if worker.poll() is not None:
                            raise RuntimeError("agent exited")
                        job = expect({200}, "GET", f"/v1/jobs/{job_id}")["job"]
                        if job["state"] == "succeeded":
                            assert job["worker_id"] == primary["node_id"], "wrong node"
                            return
                        if job["state"] in ("failed", "cancelled"):
                            raise AssertionError(f"job {job_id} failed: {job.get('error_text')}")
                        time.sleep(.5)
                    raise TimeoutError("job timed out")

                def query(engine, name, sql):
                    if engine == "postgresql":
                        args = ["psql", "-h", "127.0.0.1", "-p", "5432", "-U", "postgres",
                                "-d", name, "-v", "ON_ERROR_STOP=1", "-t", "-A", "-c", sql]
                        qenv = dict(env, PGPASSWORD=env["FUSIONPANEL_PG_PASSWORD"])
                    else:
                        args = ["mariadb", "--host=127.0.0.1", "--port=3306", "--user=root",
                                "--batch", "--skip-column-names", name, "-e", sql]
                        qenv = dict(env, MYSQL_PWD=env["FUSIONPANEL_MARIADB_PASSWORD"])
                    return subprocess.check_output(args, env=qenv, timeout=20).decode().strip()

                destinations = [
                    {"kind": "local", "base_dir": archives},
                    {"kind": "s3", "endpoint": os.environ["FP_S44_S3_ENDPOINT"],
                     "bucket": "fp-s44-backups", "region": "us-east-1",
                     "access_key": os.environ["FP_S44_S3_ACCESS"], "secret_key": os.environ["FP_S44_S3_SECRET"]},
                ]
                for engine in ("postgresql", "mariadb"):
                    ids, names = [], []
                    for _ in range(2):
                        name = "fp_" + uuid.uuid4().hex[:12]
                        created = expect({202}, "POST", "/v1/databases", {"name": name, "engine": engine}, str(uuid.uuid4()))
                        wait_job(created["job"]["id"])
                        database = created["database"]["id"]
                        for _ in range(80):
                            record = expect({200}, "GET", f"/v1/databases/{database}")["database"]
                            if record["state"] == "ready":
                                break
                            time.sleep(.25)
                        else:
                            raise AssertionError("database metadata did not become ready")
                        binding = f"/v1/databases/{database}/node-binding"
                        expect({403}, "PUT", binding, {"node_id": primary["node_id"]}, credential=other["token"])
                        expect({409}, "PUT", binding, {"node_id": other["node_id"]})
                        expect({200}, "PUT", binding, {"node_id": primary["node_id"]})
                        expect({200}, "PUT", binding, {"node_id": primary["node_id"]})
                        expect({404}, "PUT", binding, {"node_id": other["node_id"]}, who=foreign)
                        ids.append(database)
                        names.append(name)
                    query(engine, names[0], "CREATE TABLE records (id INT PRIMARY KEY, payload VARCHAR(80)); INSERT INTO records VALUES (1, 'snapshot');")
                    for index, destination in enumerate(destinations):
                        body = {"target": {"kind": "database", "database_id": ids[0]},
                                "destination": destination, "node_bound": True}
                        key = str(uuid.uuid4())
                        expect({400}, "POST", "/v1/backups", dict(body, node_bound=False), str(uuid.uuid4()))
                        result = expect({202}, "POST", "/v1/backups", body, key)
                        repeated = expect({202}, "POST", "/v1/backups", body, key)
                        assert result["job"]["id"] == repeated["job"]["id"], "create replay changed job"
                        # The foreign node cannot claim the targeted job.
                        claim = expect({200}, "POST", "/v1/jobs/claim", {"node_id": other["node_id"]},
                                       credential=other["token"])
                        assert claim["job"] is None, "foreign node claimed a job"
                        wait_job(result["job"]["id"])
                        backup = result["backup"]["id"]
                        for _ in range(80):
                            record = expect({200}, "GET", f"/v1/backups/{backup}")["backup"]
                            if record["state"] == "ready":
                                break
                            time.sleep(.25)
                        else:
                            raise AssertionError(f"backup not ready: {record['state']}")
                        query(engine, names[0], "UPDATE records SET payload='changed' WHERE id=1;")
                        restore = {"target_database_id": ids[1], "destination": destination}
                        expect({400}, "POST", f"/v1/backups/{backup}/restore",
                               dict(restore, target_database_name=names[0]), str(uuid.uuid4()))
                        expect({400}, "POST", f"/v1/backups/{backup}/restore",
                               dict(restore, target_database_id=ids[0]), str(uuid.uuid4()))
                        key = str(uuid.uuid4())
                        restored = expect({202}, "POST", f"/v1/backups/{backup}/restore", restore, key)
                        replay = expect({202}, "POST", f"/v1/backups/{backup}/restore", restore, key)
                        assert restored["job"]["id"] == replay["job"]["id"], "restore replay changed job"
                        wait_job(restored["job"]["id"])
                        assert query(engine, names[1], "SELECT payload FROM records WHERE id=1;") == ("snapshot" if index == 0 else "changed")
                        assert query(engine, names[0], "SELECT payload FROM records WHERE id=1;") == "changed", "source overwritten"
                print("PASS real API and agent, PostgreSQL/MariaDB, local/S3 restore, tenant binding and replay")
            finally:
                for process in reversed(processes):
                    process.terminate()
                    try:
                        process.wait(timeout=10)
                    except subprocess.TimeoutExpired:
                        process.kill()
                        process.wait(timeout=5)


if __name__ == "__main__":
    main()
