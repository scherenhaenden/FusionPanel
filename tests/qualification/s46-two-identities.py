#!/usr/bin/env python3
"""Qualify two real agents against the production mTLS listener on loopback."""
import hashlib
import json
import os
from pathlib import Path
import runpy
import socket
import sqlite3
import subprocess
import sys
import tempfile
import urllib.error
import urllib.request

# Reuse the bounded build, certificate and process helpers from reconnect qualification.
helpers = runpy.run_path(str(Path(__file__).with_name("s46-mtls-reconnect.py")))
build = helpers["build"]
openssl = helpers["openssl"]
wait_for = helpers["wait_for"]
stop = helpers["stop"]


def free_address():
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        return "127.0.0.1:" + str(sock.getsockname()[1])


def operator(address, path, body):
    request = urllib.request.Request(
        "http://" + address + path, data=json.dumps(body).encode(), method="POST",
        headers={"Authorization": "Bearer fixture-admin-token", "Content-Type": "application/json"},
    )
    try:
        with urllib.request.urlopen(request, timeout=5) as response:
            return response.status, json.load(response)
    except urllib.error.HTTPError as error:
        return error.code, None


def heartbeat(directory, node_id):
    try:
        with sqlite3.connect("file:" + str(directory / "api.sqlite") + "?mode=ro", uri=True) as db:
            return db.execute(
                "SELECT created_at, last_heartbeat, revoked FROM nodes WHERE node_id=?", (node_id,)
            ).fetchone()
    except sqlite3.Error:
        return None


def fingerprint(directory, name):
    der = subprocess.check_output(
        ["openssl", "x509", "-in", name + ".pem", "-outform", "DER"], cwd=directory, timeout=10
    )
    return hashlib.sha256(der).hexdigest()


def exercise(api, agent):
    with tempfile.TemporaryDirectory(prefix="fp-s46-identities-") as tmp:
        directory = Path(tmp)
        helpers["certificates"](directory)
        openssl(directory, "req", "-new", "-newkey", "rsa:2048", "-nodes", "-keyout",
                "outsider.key", "-out", "outsider.csr", "-subj", "/CN=fixture-outsider")
        (directory / "extensions").write_text("extendedKeyUsage=clientAuth\n")
        openssl(directory, "x509", "-req", "-in", "outsider.csr", "-CA", "ca.pem",
                "-CAkey", "ca.key", "-CAcreateserial", "-days", "1", "-out", "outsider.pem",
                "-extfile", "extensions")
        mesh_address = free_address()
        operator_address = free_address()
        while operator_address == mesh_address:
            operator_address = free_address()
        (directory / "address").write_text(mesh_address)
        (directory / "operator-address").write_text(operator_address)
        env = {k: v for k, v in os.environ.items() if not k.startswith("FUSIONPANEL_")}
        env["FP_S46_IDENTITIES_DIR"] = str(directory)
        processes = []

        def start(executable, test, log, identity=None):
            child_env = dict(env)
            if identity:
                child_env["FP_S46_IDENTITY"] = identity
            with (directory / log).open("ab") as stream:
                proc = subprocess.Popen(
                    [executable, test, "--ignored", "--exact", "--nocapture", "--test-threads=1"],
                    env=child_env, stdout=stream, stderr=stream,
                )
            processes.append(proc)
            return proc

        try:
            server = start(api, "mesh_tls::live_tests::serve_two_identity_fixture", "api.log")
            wait_for(lambda: (directory / "operator-ready").exists(), [server], 30, "operator API")
            inventory = []
            nodes = {}
            for name, cert in (("a", "client"), ("b", "other")):
                status, credentials = operator(operator_address, "/v1/nodes/register",
                                               {"name": "fixture-" + name})
                if status != 201 or not credentials:
                    raise RuntimeError("node registration failed")
                node_id, token = credentials["node_id"], credentials["token"]
                nodes[name] = node_id
                (directory / (name + ".json")).write_text(json.dumps(credentials))
                inventory.append({"node_id": node_id, "certificate_sha256": fingerprint(directory, cert),
                                  "token_sha256": hashlib.sha256(token.encode()).hexdigest()})
            if nodes["a"] == nodes["b"]:
                raise RuntimeError("registrations returned the same identity")
            # Replace the reconnect fixture's inventory only after both registrations.
            (directory / "enrollments.json").write_text(json.dumps(inventory))
            (directory / "enrollments-ready").touch()
            wait_for(lambda: (directory / "mesh-ready").exists(), [server], 30, "mTLS listener")
            a = start(agent, "worker::mesh_live_tests::real_two_identity_worker", "a.log", "a")
            b = start(agent, "worker::mesh_live_tests::real_two_identity_worker", "b.log", "b")

            def updated(name):
                row = heartbeat(directory, nodes[name])
                return row is not None and row[1] > row[0] and not row[2]

            wait_for(lambda: updated("a") and updated("b"), [server, a, b], 45,
                     "both authenticated heartbeats")
            status, _ = operator(operator_address, "/v1/nodes/" + nodes["b"] + "/revoke", {})
            if status != 200:
                raise RuntimeError("node revocation failed")
            wait_for(lambda: (directory / "b-rejected").exists(), [server, a], 30,
                     "revoked worker authorization rejection")
            b.wait(timeout=5)
            if b.returncode != 0:
                raise RuntimeError("revoked worker fixture failed")
            revoked = heartbeat(directory, nodes["b"])
            if not revoked or not revoked[2]:
                raise RuntimeError("revocation not persisted")
            first_a = heartbeat(directory, nodes["a"])
            wait_for(lambda: (heartbeat(directory, nodes["a"]) or ("", "", 0))[1] > first_a[1],
                     [server, a], 30, "unrevoked worker heartbeat")
            if heartbeat(directory, nodes["b"])[1] != revoked[1]:
                raise RuntimeError("revoked node heartbeat changed")
            status, _ = operator(operator_address, "/v1/nodes/register", {"name": "fixture-b"})
            if status != 409:
                raise RuntimeError("revoked identity could be re-enrolled")
            (directory / "stop-a").touch()
            a.wait(timeout=10)
            if a.returncode != 0:
                raise RuntimeError("unrevoked worker fixture failed")
            print("PASS: two real mTLS agents, cross-identity/token/CA rejection, revocation and isolation")
        except Exception:
            for log in ("api.log", "a.log", "b.log"):
                path = directory / log
                if path.exists():
                    print(log + ":\n" + path.read_text(errors="replace")[-4000:], file=sys.stderr)
            raise
        finally:
            for proc in reversed(processes):
                stop(proc)


if __name__ == "__main__":
    api = build(["-p", "fusionpanel-api", "--bin", "fusionpanel-api"], "fusionpanel-api")
    agent = build(["--manifest-path", "crates/agent/Cargo.toml", "--lib"], "agent")
    exercise(api, agent)
