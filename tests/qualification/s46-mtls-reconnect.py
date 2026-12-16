#!/usr/bin/env python3
"""Exercise the real agent worker and API TLS router across an API crash."""
import hashlib
import json
import os
from pathlib import Path
import socket
import sqlite3
import subprocess
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parents[2]


def build(args, name):
    command = ["cargo", "test", "--locked", *args, "--no-run",
               "--message-format=json-render-diagnostics"]
    result = subprocess.run(command, cwd=ROOT, stdout=subprocess.PIPE,
                            text=True, timeout=900, check=True)
    artifacts = []
    for line in result.stdout.splitlines():
        try:
            event = json.loads(line)
        except json.JSONDecodeError:
            continue
        if (event.get("reason") == "compiler-artifact" and event.get("executable")
                and event["profile"]["test"] and event["target"]["name"] == name):
            artifacts.append(event["executable"])
    if len(artifacts) != 1:
        raise RuntimeError(f"expected one test executable for {name}, got {len(artifacts)}")
    return artifacts[0]


def openssl(directory, *args):
    subprocess.run(["openssl", *args], cwd=directory, stdout=subprocess.DEVNULL,
                   stderr=subprocess.PIPE, timeout=30, check=True)


def certificates(directory):
    for name in ("ca", "other-ca"):
        openssl(directory, "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "1",
                "-keyout", name + ".key", "-out", name + ".pem",
                "-subj", "/CN=fixture-" + name)
    for name, usage in (("server", "serverAuth"), ("client", "clientAuth"), ("other", "clientAuth")):
        openssl(directory, "req", "-new", "-newkey", "rsa:2048", "-nodes",
                "-keyout", name + ".key", "-out", name + ".csr", "-subj", "/CN=fixture-" + name)
        extensions = "extendedKeyUsage=" + usage + "\n"
        if name == "server":
            extensions += "subjectAltName=IP:127.0.0.1\n"
        (directory / "extensions").write_text(extensions)
        openssl(directory, "x509", "-req", "-in", name + ".csr", "-CA", "ca.pem",
                "-CAkey", "ca.key", "-CAcreateserial", "-days", "1", "-out", name + ".pem",
                "-extfile", "extensions")
    der = subprocess.check_output(["openssl", "x509", "-in", "client.pem", "-outform", "DER"],
                                  cwd=directory, timeout=10)
    inventory = [{"node_id": "00000000-0000-0000-0000-00000000002a",
                  "certificate_sha256": hashlib.sha256(der).hexdigest(),
                  "token_sha256": hashlib.sha256(b"fixture-node-token").hexdigest()}]
    (directory / "enrollments.json").write_text(json.dumps(inventory))


def wait_for(predicate, processes, seconds, description):
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        for proc in processes:
            if proc.poll() is not None:
                raise RuntimeError(f"process exited {proc.returncode} while waiting for {description}")
        if predicate():
            return
        time.sleep(0.1)
    raise RuntimeError("timeout waiting for " + description)


def heartbeat(directory):
    try:
        with sqlite3.connect("file:" + str(directory / "api.sqlite") + "?mode=ro", uri=True) as db:
            row = db.execute("SELECT last_heartbeat FROM nodes WHERE name = 'fixture-node'").fetchone()
            return row[0] if row else None
    except sqlite3.Error:
        return None


def stop(proc):
    if proc.poll() is None:
        proc.terminate()
        try:
            proc.wait(timeout=5)
        except subprocess.TimeoutExpired:
            proc.kill()
            proc.wait(timeout=5)


def exercise(api, agent):
    with tempfile.TemporaryDirectory(prefix="fp-s46-mtls-") as tmp:
        directory = Path(tmp)
        certificates(directory)
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            address = "127.0.0.1:" + str(sock.getsockname()[1])
        (directory / "address").write_text(address)
        env = {k: v for k, v in os.environ.items() if not k.startswith("FUSIONPANEL_")}
        env["FP_S46_MTLS_DIR"] = str(directory)
        processes = []
        def start(executable, test, log):
            with (directory / log).open("ab") as stream:
                proc = subprocess.Popen([executable, test, "--ignored", "--exact", "--nocapture",
                                         "--test-threads=1"], env=env, stdout=stream, stderr=stream)
            processes.append(proc)
            return proc
        try:
            server = start(api, "mesh_tls::live_tests::serve_fixture", "api.log")
            wait_for(lambda: (directory / "ready").exists(), [server], 30, "API listener")
            worker = start(agent, "worker::mesh_live_tests::real_worker_reconnects_after_api_restart", "worker.log")
            wait_for(lambda: heartbeat(directory) not in (None, "1970-01-01T00:00:00Z"), [server, worker], 40, "first authenticated heartbeat")
            first = heartbeat(directory)
            # Kill only the API process created by this fixture.
            server.kill()
            server.wait(timeout=5)
            (directory / "ready").unlink()
            wait_for(lambda: "Agent heartbeat failed; retrying" in (directory / "worker.log").read_text(),
                     [worker], 40, "worker retry during outage")
            time.sleep(2)
            restarted = start(api, "mesh_tls::live_tests::serve_fixture", "api-restarted.log")
            wait_for(lambda: (directory / "ready").exists(), [worker, restarted], 30, "restarted API")
            wait_for(lambda: (heartbeat(directory) or "") > first, [worker, restarted], 40,
                     "authenticated heartbeat after restart")
            (directory / "stop-worker").touch()
            worker.wait(timeout=15)
            if worker.returncode != 0:
                raise RuntimeError("agent fixture failed")
            print("PASS: real mTLS worker rejected wrong identity/token/CA and resumed heartbeat after API crash")
        except Exception:
            for log in ("api.log", "api-restarted.log", "worker.log"):
                path = directory / log
                if path.exists():
                    print(log + ":\n" + path.read_text(errors="replace")[-6000:], file=sys.stderr)
            raise
        finally:
            for proc in reversed(processes):
                stop(proc)


if __name__ == "__main__":
    api = build(["-p", "fusionpanel-api", "--bin", "fusionpanel-api"], "fusionpanel-api")
    agent = build(["--manifest-path", "crates/agent/Cargo.toml", "--lib"], "agent")
    exercise(api, agent)
