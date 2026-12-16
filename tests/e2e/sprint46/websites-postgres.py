#!/usr/bin/env python3
"""Exercise website lifecycle through two real APIs and isolated TLS PostgreSQL."""
import concurrent.futures
import json
import os
from pathlib import Path
import socket
import sqlite3
import subprocess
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
    with tempfile.TemporaryDirectory(prefix="fp-s46-websites-") as tmp:
        root = Path(tmp)
        db = root / "panel.sqlite"
        tenant, other = str(uuid.uuid4()), str(uuid.uuid4())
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

        def request(port, path, body=None, key=None, owner=tenant, token="fixture-admin", method=None):
            headers = {"Authorization": "Bearer " + token, "Content-Type": "application/json",
                       "X-FusionPanel-Tenant-ID": owner}
            if key:
                headers["Idempotency-Key"] = key
            req = urllib.request.Request(f"http://127.0.0.1:{port}{path}", headers=headers,
                data=None if body is None else json.dumps(body).encode(), method=method)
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
            log = (root / f"{name}.log").open("w+")
            logs.append(log)
            proc = subprocess.Popen([str(binaries / "fusionpanel-api")],
                env=dict(env, FUSIONPANEL_LISTEN=f"127.0.0.1:{port}"), stdout=log, stderr=log)
            processes.append(proc)
            for _ in range(160):
                if proc.poll() is not None:
                    raise RuntimeError(f"{name} exited before startup")
                try:
                    if request(port, "/v1/health")[0] == 200:
                        return proc, port
                except OSError:
                    pass
                time.sleep(0.25)
            raise RuntimeError(f"{name} startup timed out")

        def site(domain):
            return {"kind": "static", "domain": domain,
                    "document_root": f"/srv/fusionpanel/sites/{domain}"}

        try:
            seed, _ = start(base, "bootstrap")
            stop(seed)
            with sqlite3.connect(db) as conn:
                for t in (tenant, other):
                    conn.execute("INSERT INTO resources VALUES(?,?,?,1,?,NULL)",
                                 (str(uuid.uuid4()), t, '"PlatformManaged"', '{}'))
            seed, port = start(base, "before")
            body = site("before.example")
            status, created = request(port, "/v1/websites", body, key="before")
            assert status == 202, (status, created)
            site_id, job_id = created["site"]["id"], created["job"]["id"]
            stop(seed)
            dsn, ca = os.environ["FP_S46_IDENTITY_PG_DSN"], os.environ["FP_S46_IDENTITY_PG_CA"]
            cli_env = dict(base, FUSIONPANEL_POSTGRES_DSN=dsn)
            command = [str(binaries / "fusionpanel-control-replica"), "--sqlite", str(db),
                       "--ca-der", ca, "activate-websites", "--confirm-websites-cutover"]
            with sqlite3.connect(db) as conn:
                snapshot = conn.execute("SELECT site_snapshot FROM website_operations").fetchone()[0]
                conn.execute("UPDATE website_operations SET site_snapshot='invalid'")
            assert subprocess.run(command, env=cli_env, timeout=60, capture_output=True).returncode != 0
            with sqlite3.connect(db) as conn:
                conn.execute("UPDATE website_operations SET site_snapshot=?", (snapshot,))
            result = subprocess.check_output(command, env=cli_env, text=True, timeout=60)
            source = next(part.split("=", 1)[1] for part in result.split() if part.startswith("source="))
            with sqlite3.connect(db) as conn:
                try:
                    conn.execute("UPDATE websites SET domain='forbidden.example'")
                    raise AssertionError("SQLite website fence allowed a write")
                except sqlite3.IntegrityError:
                    pass
            assert subprocess.run([str(binaries / "fusionpanel-api")],
                env=dict(base, FUSIONPANEL_LISTEN="127.0.0.1:0"), timeout=15, capture_output=True).returncode != 0
            pg_env = dict(base, FUSIONPANEL_POSTGRES_WEBSITES="1", FUSIONPANEL_WEBSITES_POSTGRES_DSN=dsn,
                          FUSIONPANEL_WEBSITES_POSTGRES_SOURCE_ID=source, FUSIONPANEL_WEBSITES_POSTGRES_CA_DER=ca)
            first, a = start(pg_env, "first")
            second, b = start(pg_env, "second")
            path = f"/v1/websites/{site_id}"
            assert request(b, path)[1]["website"]["id"] == site_id
            assert request(b, path, owner=other)[0] == 404
            assert request(b, path + "/tls", owner=other)[0] == 404
            assert request(b, path + "/tls")[0] == 200
            status, replay = request(b, "/v1/websites", body, key="before")
            assert status == 202 and replay["job"]["id"] == job_id
            assert request(b, "/v1/websites", site("changed.example"), key="before")[0] == 409
            status, node = request(a, "/v1/nodes/register", {"name": "website-fixture"})
            assert status == 201
            status, claim = request(a, "/v1/jobs/claim", {"node_id": node["node_id"]}, token=node["token"])
            assert status == 200 and claim["job"]["id"] == job_id
            assert request(b, f"/v1/jobs/{job_id}/complete", {"node_id": node["node_id"], "state": "succeeded"},
                           token=node["token"])[0] == 204
            assert request(a, path)[1]["website"]["state"] == "active"
            with concurrent.futures.ThreadPoolExecutor(max_workers=2) as pool:
                results = list(pool.map(lambda p: request(p[0], "/v1/websites", site("race.example"),
                    key=p[1], owner=p[2])[0], [(a, "race-a", tenant), (b, "race-b", other)]))
            assert sorted(results) == [202, 409], results
            stop(first)
            first, a = start(pg_env, "reopened")
            assert request(a, path)[1]["website"]["state"] == "active"
            assert request(a, path, key="delete", method="DELETE")[0] == 202
            assert request(b, path)[1]["website"]["state"] == "deleting"
            with sqlite3.connect(db) as conn:
                assert conn.execute("SELECT state FROM websites WHERE site_id=?", (site_id,)).fetchone()[0] == "provisioning"
            print("PASS: real TLS website cutover, two API replicas, isolation, replay, race, completion and restart")
        except Exception:
            for log in logs:
                log.flush()
                log.seek(0)
                print(Path(log.name).name + ":\n" + log.read()[-4000:], file=__import__("sys").stderr)
            raise
        finally:
            for proc in reversed(processes):
                stop(proc)
            for log in logs:
                log.close()


if __name__ == "__main__":
    main()
