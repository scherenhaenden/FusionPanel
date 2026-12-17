#!/usr/bin/env python3
"""Crash an API leader, observe PostgreSQL lease promotion and real mTLS reconnect.

Only loopback processes and the disposable PostgreSQL fixture are used. The
PostgreSQL server itself is not failed over by this test.
"""
import json
import os
from pathlib import Path
import runpy
import select
import socket
import socketserver
import sqlite3
import subprocess
import sys
import tempfile
import threading
import time
import urllib.error
import urllib.request
import uuid

ROOT = Path(__file__).resolve().parents[2]
HELPERS = runpy.run_path(str(Path(__file__).with_name("s46-mtls-reconnect.py")))


def address():
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        return "127.0.0.1:" + str(sock.getsockname()[1])


def wait(predicate, processes, seconds, description):
    HELPERS["wait_for"](predicate, processes, seconds, description)


def request(addr, path, body=None, tenant=None):
    headers = {"Authorization": "Bearer fixture-admin-token", "Content-Type": "application/json"}
    if tenant:
        headers["X-FusionPanel-Tenant-ID"] = tenant
    req = urllib.request.Request("http://" + addr + path,
        data=None if body is None else json.dumps(body).encode(), headers=headers)
    try:
        with urllib.request.urlopen(req, timeout=5) as response:
            data = response.read()
            return response.status, json.loads(data) if data else None
    except urllib.error.HTTPError as error:
        return error.code, None


def main():
    binaries = Path(os.environ["CARGO_TARGET_DIR"]) / "debug"
    subprocess.run(["cargo", "build", "--locked", "-p", "fusionpanel-api", "-p", "fusionpanel-cli",
                    "--bin", "fusionpanel-api", "--bin", "fusionpanel-control-replica"],
                   cwd=ROOT, timeout=1200, check=True)
    api = HELPERS["build"](["-p", "fusionpanel-api", "--bin", "fusionpanel-api"], "fusionpanel-api")
    agent = HELPERS["build"](["--manifest-path", "crates/agent/Cargo.toml", "--lib"], "agent")
    stop = HELPERS["stop"]
    with tempfile.TemporaryDirectory(prefix="fp-s46-failover-") as tmp:
        root = Path(tmp)
        HELPERS["certificates"](root)
        db = root / "api.sqlite"
        env = {k: v for k, v in os.environ.items() if not k.startswith("FUSIONPANEL_")}
        env.update(FUSIONPANEL_ADMIN_TOKEN="fixture-admin-token", FUSIONPANEL_DATABASE_URL=str(db),
                   FP_S46_FAILOVER_DIR=str(root))
        processes, logs = [], []
        proxy = None
        def start(command, child_env, name):
            log = (root / (name + ".log")).open("w+")
            logs.append(log)
            proc = subprocess.Popen(command, env=child_env, stdout=log, stderr=log, cwd=ROOT)
            processes.append(proc)
            return proc
        def fixture(binary, test, child_env, name):
            return start([binary, test, "--ignored", "--exact", "--nocapture", "--test-threads=1"], child_env, name)
        try:
            bootstrap_addr = address()
            seed = start([str(binaries / "fusionpanel-api")], dict(env, FUSIONPANEL_LISTEN=bootstrap_addr), "seed")
            def ready():
                try:
                    return request(bootstrap_addr, "/v1/health")[0] == 200
                except OSError:
                    return False
            wait(ready, [seed], 40, "bootstrap API")
            status, node = request(bootstrap_addr, "/v1/nodes/register", {"name": "fixture-failover"})
            assert status == 201 and node
            (root / "node.json").write_text(json.dumps(node))
            stop(seed)
            resource = str(uuid.uuid4())
            tenant = str(uuid.uuid4())
            with sqlite3.connect(db) as conn:
                conn.execute("INSERT INTO resources VALUES(?,?,?,1,?,NULL)",
                             (resource, tenant, '"PlatformManaged"', '{"value":1}'))
            dsn = os.environ["FP_S46_IDENTITY_PG_DSN"]
            ca = os.environ["FP_S46_IDENTITY_PG_CA"]
            cli_env = dict(env, FUSIONPANEL_POSTGRES_DSN=dsn)
            command = [str(binaries / "fusionpanel-control-replica"), "--sqlite", str(db), "--ca-der", ca]
            output = subprocess.check_output([*command, "snapshot"], env=cli_env, text=True, timeout=60)
            source = next(part.split("=", 1)[1] for part in output.split() if part.startswith("source="))
            subprocess.run([*command, "activate-resources", "--confirm-resource-only-cutover"],
                           env=cli_env, timeout=60, check=True)
            pg_env = dict(cli_env, FUSIONPANEL_POSTGRES_SOURCE_ID=source, FUSIONPANEL_POSTGRES_CA_DER=ca)
            for name in ("a", "b"):
                for kind in ("operator", "mesh"):
                    (root / f"{name}-{kind}").write_text(address())
            inventory = json.loads((root / "enrollments.json").read_text())
            inventory[0]["node_id"] = node["node_id"]
            import hashlib
            inventory[0]["token_sha256"] = hashlib.sha256(node["token"].encode()).hexdigest()
            (root / "enrollments.json").write_text(json.dumps(inventory))
            def replica(name):
                proc = fixture(api, "mesh_tls::live_tests::serve_failover_fixture",
                               dict(pg_env, FP_S46_FAILOVER_REPLICA=name), "api-" + name)
                wait(lambda: (root / f"{name}-ready").exists(), [proc], 40, "API " + name)
                return proc
            def leader(name):
                try:
                    status, health = request((root / f"{name}-operator").read_text(), "/v1/control/leader")
                    return health if status == 200 else None
                except OSError:
                    return None
            def wait_leader(name, previous=None):
                result = []
                def check():
                    value = leader(name)
                    if value and (previous is None or value["fencing_token"] > previous["fencing_token"]):
                        result.append(value)
                        return True
                    return False
                wait(check, [p for p in processes if p.poll() is None], 35, "leader " + name)
                return result[0]
            primary = replica("a")
            old = wait_leader("a")
            secondary = replica("b")
            assert wait_leader("b")["owner"] == old["owner"]
            class Forward(socketserver.BaseRequestHandler):
                def handle(self):
                    upstream = None
                    for name in ("a", "b"):
                        host, port = (root / f"{name}-mesh").read_text().split(":")
                        try:
                            upstream = socket.create_connection((host, int(port)), timeout=2)
                            if name == "b":
                                self.server.reached_secondary.set()
                            break
                        except OSError:
                            continue
                    if upstream is None:
                        return
                    with upstream:
                        upstream.settimeout(None)
                        sockets = (self.request, upstream)
                        try:
                            while True:
                                readable, _, _ = select.select(sockets, [], [], 5)
                                for source_sock in readable:
                                    data = source_sock.recv(65536)
                                    if not data:
                                        return
                                    (upstream if source_sock is self.request else self.request).sendall(data)
                        except OSError:
                            return
            class Proxy(socketserver.ThreadingTCPServer):
                allow_reuse_address = True
                daemon_threads = True
            proxy = Proxy(("127.0.0.1", 0), Forward)
            proxy.reached_secondary = threading.Event()
            threading.Thread(target=proxy.serve_forever, daemon=True).start()
            (root / "address").write_text("127.0.0.1:" + str(proxy.server_address[1]))
            worker = fixture(agent, "worker::mesh_live_tests::real_worker_fails_over", env, "worker")
            def heartbeat():
                try:
                    with sqlite3.connect(f"file:{db}?mode=ro", uri=True) as conn:
                        row = conn.execute("SELECT last_heartbeat,created_at FROM nodes WHERE node_id=?", (node["node_id"],)).fetchone()
                        return row[0] if row and row[0] > row[1] else None
                except sqlite3.Error:
                    return None
            wait(lambda: heartbeat() not in (None, "1970-01-01T00:00:00Z"), [primary, secondary, worker], 45,
                 "first authenticated heartbeat")
            primary.kill()
            primary.wait(timeout=5)
            promoted = wait_leader("b", old)
            assert promoted["owner"] != old["owner"] and promoted["resource_count"] >= 1
            wait(proxy.reached_secondary.is_set, [secondary, worker], 45, "mTLS reconnect to secondary")
            last = heartbeat()
            wait(lambda: (heartbeat() or "") > (last or ""), [secondary, worker], 45,
                 "authenticated heartbeat after promotion")
            status, value = request((root / "b-operator").read_text(), "/v1/control/resources/" + resource, tenant=tenant)
            assert status == 200 and value["desired_state"]["value"] == 1
            status, _ = request((root / "b-operator").read_text(), "/v1/control/resources/" + resource, tenant=str(uuid.uuid4()))
            assert status == 404
            (root / "stop-worker").touch()
            worker.wait(timeout=15)
            assert worker.returncode == 0
            print("PASS: API crash, PostgreSQL fenced leader promotion and real agent mTLS heartbeat on secondary")
        except Exception:
            for log in logs:
                log.flush()
                log.seek(0)
                print(Path(log.name).name + ":\n" + log.read()[-4000:], file=sys.stderr)
            raise
        finally:
            for proc in reversed(processes):
                stop(proc)
            if proxy is not None:
                proxy.shutdown()
                proxy.server_close()
            for log in logs:
                log.close()


if __name__ == "__main__":
    main()
