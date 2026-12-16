#!/usr/bin/env python3
"""Real loopback API and two agent processes. No privileged operations."""
import json
import os
from pathlib import Path
import signal
import socket
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.request
import uuid


def main():
    api, agent = (str(Path(p).resolve()) for p in sys.argv[1:3])
    admin = uuid.uuid4().hex + uuid.uuid4().hex
    children = []
    with tempfile.TemporaryDirectory(prefix="fp-s49-nodes-") as tmp:
        root = Path(tmp)
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            port = sock.getsockname()[1]
        base = f"http://127.0.0.1:{port}"
        env = {k: v for k, v in os.environ.items() if not k.startswith("FUSIONPANEL_")}
        env.update(FUSIONPANEL_LISTEN=f"127.0.0.1:{port}",
                   FUSIONPANEL_DATABASE_URL=str(root / "panel.sqlite"),
                   FUSIONPANEL_ADMIN_TOKEN=admin, FUSIONPANEL_COOKIE_SECURE="false")
        opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))

        def request(path, body=None, token=admin, key=None):
            headers = {"Authorization": "Bearer " + token, "Content-Type": "application/json"}
            if key:
                headers["Idempotency-Key"] = key
            req = urllib.request.Request(base + path, headers=headers,
                data=None if body is None else json.dumps(body).encode())
            try:
                with opener.open(req, timeout=5) as response:
                    data = response.read()
                    return response.status, json.loads(data) if data else None
            except urllib.error.HTTPError as error:
                return error.code, None

        def expect(path, body=None, token=admin, key=None, status=200):
            code, data = request(path, body, token, key)
            if code != status:
                raise RuntimeError(f"{path.split('/')[1:3]} returned {code}, expected {status}")
            return data

        def start(binary, child_env, label):
            with (root / (label + ".log")).open("ab") as log:
                proc = subprocess.Popen([binary], env=child_env, stdout=log, stderr=log)
            children.append(proc)
            return proc

        def stop(proc, kill=False):
            if proc.poll() is None:
                proc.kill() if kill else proc.terminate()
                try:
                    proc.wait(timeout=10)
                except subprocess.TimeoutExpired:
                    proc.kill()
                    proc.wait(timeout=5)

        def wait_until(check, description, seconds=45):
            deadline = time.monotonic() + seconds
            while time.monotonic() < deadline:
                try:
                    result = check()
                    if result:
                        return result
                except (OSError, urllib.error.URLError):
                    pass
                time.sleep(0.25)
            raise RuntimeError(description + " timed out")

        def start_api():
            proc = start(api, env, "api")
            def ready():
                if proc.poll() is not None:
                    raise RuntimeError("API exited during startup")
                return request("/v1/health")[0] == 200
            wait_until(ready, "API startup")
            return proc

        def start_agent(node, label):
            child_env = {k: v for k, v in env.items() if k != "FUSIONPANEL_ADMIN_TOKEN"}
            child_env.update(FUSIONPANEL_API_URL=base, FUSIONPANEL_AGENT_MODE="http",
                             FUSIONPANEL_NODE_ID=node["node_id"], FUSIONPANEL_NODE_TOKEN=node["token"])
            return start(agent, child_env, label)

        def enqueue(key):
            return expect("/v1/jobs", {"operation": "system.info", "payload": {}},
                          key=key, status=201)["job"]["id"]

        def job(job_id):
            return expect("/v1/jobs/" + job_id)["job"]

        def succeeded(job_id, node):
            current = job(job_id)
            if current["state"] == "failed":
                raise RuntimeError("worker reported failed system.info")
            return current if current["state"] == "succeeded" and current["worker_id"] == node["node_id"] else None

        try:
            server = start_api()
            a = expect("/v1/nodes/register", {"name": "s49-alpha"}, status=201)
            b = expect("/v1/nodes/register", {"name": "s49-beta"}, status=201)
            assert a["node_id"] != b["node_id"] and a["token"] != b["token"]
            expect("/v1/nodes/" + b["node_id"] + "/heartbeat", {}, token=a["token"], status=401)
            expect("/v1/nodes/" + b["node_id"] + "/heartbeat", {}, token=b["token"], status=204)
            worker_a = start_agent(a, "alpha")
            first = enqueue("s49-first")
            wait_until(lambda: succeeded(first, a), "first worker execution")
            # Pause the real worker at a deterministic boundary. Claim as its
            # identity over the real API to emulate a crash immediately after claim.
            os.kill(worker_a.pid, signal.SIGSTOP)
            os.waitpid(worker_a.pid, os.WUNTRACED)
            interrupted = enqueue("s49-interrupted")
            claimed = expect("/v1/jobs/claim", {"node_id": a["node_id"]}, token=a["token"])["job"]
            assert claimed["id"] == interrupted and claimed["state"] == "running"
            stop(worker_a, kill=True)
            expect("/v1/nodes/" + a["node_id"] + "/revoke", {}, status=200)
            expect("/v1/nodes/" + a["node_id"] + "/heartbeat", {}, token=a["token"], status=401)
            expect("/v1/jobs/claim", {"node_id": a["node_id"]}, token=a["token"], status=401)
            stop(server)
            server = start_api()
            expect("/v1/nodes/" + a["node_id"] + "/heartbeat", {}, token=a["token"], status=401)
            expect("/v1/nodes/register", {"name": "s49-alpha"}, status=409)
            expect("/v1/nodes/" + b["node_id"] + "/heartbeat", {}, token=b["token"], status=204)
            assert expect("/v1/jobs", {"operation": "system.info", "payload": {}},
                          key="s49-interrupted")["job"]["id"] == interrupted
            current = job(interrupted)
            assert current["state"] == "running" and current["worker_id"] == a["node_id"]
            expect("/v1/jobs/" + interrupted + "/reconcile",
                   {"reconciled": False, "retry": True}, status=409)
            queued = expect("/v1/jobs/" + interrupted + "/reconcile",
                            {"reconciled": True, "retry": True})["job"]
            assert queued["state"] == "queued" and queued["reconciled"]
            worker_b = start_agent(b, "beta")
            recovered = wait_until(lambda: succeeded(interrupted, b), "second worker recovery")
            assert recovered["claim_epoch"] > claimed["claim_epoch"]
            logs = expect("/v1/jobs/" + interrupted + "/logs")["logs"]
            assert any("system.info" in entry["text"] for entry in logs)
            assert worker_b.poll() is None
            expect("/v1/nodes/" + a["node_id"] + "/heartbeat", {}, token=a["token"], status=401)
            print("PASS two real agents, credential isolation/revocation, API restart, durable claim and explicit recovery")
        finally:
            for proc in reversed(children):
                stop(proc, kill=True)


if __name__ == "__main__":
    main()
