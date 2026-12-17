#!/usr/bin/env python3
"""Exercise real API job queues after an explicit offline PostgreSQL cutover."""
import concurrent.futures
import json
import os
from pathlib import Path
import socket
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.request


def main():
    binaries = Path(sys.argv[1]).resolve()
    with tempfile.TemporaryDirectory(prefix="fp-jobs-api-") as tmp:
        root = Path(tmp)
        db = root / "panel.sqlite"
        processes, logs = [], []
        admin = "fixture-only-admin"
        base = dict(os.environ, FUSIONPANEL_ADMIN_TOKEN=admin, FUSIONPANEL_DATABASE_URL=str(db))
        for key in ("FUSIONPANEL_JOB_POSTGRES_DSN", "FUSIONPANEL_JOB_POSTGRES_CA_DER",
                    "FUSIONPANEL_POSTGRES_DSN", "FUSIONPANEL_POSTGRES_SOURCE_ID",
                    "FUSIONPANEL_POSTGRES_CA_DER"):
            base.pop(key, None)

        def request(port, path, body=None, token=admin, key=None):
            headers = {"Authorization": "Bearer " + token, "Content-Type": "application/json"}
            if key:
                headers["Idempotency-Key"] = key
            req = urllib.request.Request(f"http://127.0.0.1:{port}{path}",
                data=None if body is None else json.dumps(body).encode(), headers=headers)
            try:
                with urllib.request.urlopen(req, timeout=15) as response:
                    data = response.read()
                    return response.status, json.loads(data) if data else None
            except urllib.error.HTTPError as error:
                return error.code, error.read().decode()

        def start(env):
            with socket.socket() as sock:
                sock.bind(("127.0.0.1", 0))
                port = sock.getsockname()[1]
            log = (root / f"api-{port}.log").open("w+")
            logs.append(log)
            proc = subprocess.Popen([str(binaries / "fusionpanel-api")],
                env=dict(env, FUSIONPANEL_LISTEN=f"127.0.0.1:{port}"), stdout=log, stderr=log)
            processes.append(proc)
            for _ in range(160):
                if proc.poll() is not None:
                    log.seek(0)
                    raise RuntimeError("API exited: " + log.read())
                try:
                    if request(port, "/v1/health")[0] == 200:
                        return proc, port
                except OSError:
                    pass
                time.sleep(0.25)
            raise RuntimeError("API startup timed out")

        def stop(proc):
            if proc.poll() is None:
                proc.terminate()
                try:
                    proc.wait(timeout=10)
                except subprocess.TimeoutExpired:
                    proc.kill()
                    proc.wait()

        try:
            seed, port = start(base)
            status, node = request(port, "/v1/nodes/register", {"name": "fixture-node"})
            assert status in (200, 201), (status, node)
            node_id, token = node["node_id"], node["token"]
            assert request(port, f"/v1/nodes/{node_id}/eligibility", {"eligible": True})[0] == 200
            body = {"operation": "system.info", "payload": {}}
            status, result = request(port, "/v1/jobs", body, key="before-cutover")
            assert status in (200, 201), (status, result)
            job_id = result["job"]["id"]
            stop(seed)
            dsn, ca = os.environ["FP_S46_JOBS_PG_DSN"], os.environ["FP_S46_JOBS_PG_CA"]
            subprocess.run([str(binaries / "fusionpanel-jobs-migrate"), "--sqlite", str(db),
                "--confirm-offline-cutover"], check=True,
                env=dict(base, FP_JOBS_PG_DSN=dsn, FP_JOBS_PG_CA_DER=ca))
            pg_env = dict(base, FUSIONPANEL_JOB_POSTGRES_DSN=dsn,
                          FUSIONPANEL_JOB_POSTGRES_CA_DER=ca)
            primary, first = start(pg_env)
            _, second = start(pg_env)
            assert request(second, f"/v1/jobs/{job_id}")[0] == 200
            assert request(second, "/v1/jobs", body, key="before-cutover")[0] == 200
            with concurrent.futures.ThreadPoolExecutor(max_workers=2) as pool:
                claims = list(pool.map(lambda p: request(p, "/v1/jobs/claim",
                    {"node_id": node_id}, token), (first, second)))
            claimed = [r[1]["job"] for r in claims if r[0] == 200 and r[1]["job"]]
            assert len(claimed) == 1, claims
            epoch = claimed[0]["claim_epoch"]
            log_path = f"/v1/jobs/{job_id}/logs"
            log = {"node_id": node_id, "stream": "stdout", "text": "qualified"}
            assert request(first, log_path, log, token)[0] == 409
            assert request(first, log_path, dict(log, claim_epoch=epoch+1), token)[0] == 409
            assert request(second, log_path, dict(log, claim_epoch=epoch), token)[0] == 201
            stop(primary)
            complete = {"node_id": node_id, "state": "succeeded", "claim_epoch": epoch}
            assert request(second, f"/v1/jobs/{job_id}/complete", dict(complete, claim_epoch=epoch+1), token)[0] == 409
            assert request(second, f"/v1/jobs/{job_id}/complete", complete, token)[0] == 204
            _, restarted = start(pg_env)
            assert request(restarted, f"/v1/jobs/{job_id}")[1]["job"]["state"] == "succeeded"
            assert request(restarted, log_path)[0] == 200
            print("PASS real PostgreSQL job API cutover, concurrent claim, epoch fencing and replica restart")
        finally:
            for proc in processes:
                stop(proc)
            for log in logs:
                log.close()


if __name__ == "__main__":
    main()
