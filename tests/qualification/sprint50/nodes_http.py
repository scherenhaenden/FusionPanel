#!/usr/bin/env python3
"""Exercise the actual API's node bearer authentication on loopback.

This does not qualify signed RPC. The API currently uses per-node bearer tokens.
"""

import hashlib
import hmac
import json
import os
from pathlib import Path
import secrets
import socket
import sqlite3
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.request
import uuid


def main(binary_path=None, signed=False):
    if binary_path is None:
        if len(sys.argv) != 2:
            raise SystemExit("usage: nodes_http.py /absolute/path/to/fusionpanel-api")
        binary_path = sys.argv[1]
    binary = Path(binary_path)
    if not binary.is_absolute() or not binary.is_file():
        raise SystemExit("BLOCKED: API executable is required")

    # The API accepts a listen address, not an inherited socket. A port collision
    # fails startup instead of falling back to a different service.
    with socket.socket() as reservation:
        reservation.bind(("127.0.0.1", 0))
        port = reservation.getsockname()[1]
    admin = secrets.token_hex(32)
    opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))

    def request(method, path, token, body=None, extra_headers=None):
        data = None if body is None else json.dumps(body).encode()
        req = urllib.request.Request(
            f"http://127.0.0.1:{port}{path}",
            data=data,
            headers={"Authorization": f"Bearer {token}", "Content-Type": "application/json", **(extra_headers or {})},
            method=method,
        )
        try:
            response = opener.open(req, timeout=3)
        except urllib.error.HTTPError as error:
            response = error
        with response:
            payload = response.read(65537)
            if len(payload) > 65536:
                raise RuntimeError("response exceeded fixture limit")
            return response.status, json.loads(payload) if payload else None

    def expect(status, method, path, token, body=None, extra_headers=None):
        actual, payload = request(method, path, token, body, extra_headers)
        if actual != status:
            raise RuntimeError(f"{method} {path.split('/')[1:3]}: expected {status}, got {actual}")
        return payload

    with tempfile.TemporaryDirectory(prefix="s50-nodes-http-") as directory:
        env = {
            "PATH": os.defpath,
            "HOME": directory,
            "FUSIONPANEL_ADMIN_TOKEN": admin,
            "FUSIONPANEL_LISTEN": f"127.0.0.1:{port}",
            "FUSIONPANEL_DATABASE_URL": str(Path(directory) / "control.sqlite"),
        }
        with subprocess.Popen(
            [str(binary)], env=env, stdin=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
        ) as process:
            try:
                # Readiness is an authenticated API operation, not just a TCP port.
                for _ in range(150):
                    if process.poll() is not None:
                        raise RuntimeError("API exited before readiness")
                    try:
                        status, _ = request("GET", "/v1/nodes", admin)
                        if status == 200 and process.poll() is None:
                            break
                    except (OSError, urllib.error.URLError, ValueError):
                        pass
                    time.sleep(0.2)
                else:
                    raise RuntimeError("API did not become ready")

                a = expect(201, "POST", "/v1/nodes/register", admin, {"name": "fixture-a"})
                b = expect(201, "POST", "/v1/nodes/register", admin, {"name": "fixture-b"})
                if not a["token"] or not b["token"] or a["token"] == b["token"] or a["node_id"] == b["node_id"]:
                    raise RuntimeError("node identities were not distinct")
                worker_binary = os.environ.get("FUSIONPANEL_NODES_AGENT_BINARY")
                if worker_binary:
                    worker_path = Path(worker_binary)
                    if not worker_path.is_absolute() or not worker_path.is_file():
                        raise RuntimeError("real worker executable is required")
                    worker_env = {
                        "PATH": os.defpath, "HOME": directory,
                        "FUSIONPANEL_AGENT_MODE": "http",
                        "FUSIONPANEL_API_URL": f"http://127.0.0.1:{port}",
                        "FUSIONPANEL_NODE_ID": a["node_id"],
                        "FUSIONPANEL_NODE_TOKEN": a["token"],
                    }
                    with subprocess.Popen(
                        [str(worker_path)], env=worker_env, stdin=subprocess.DEVNULL,
                        stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                    ) as worker:
                        try:
                            for _ in range(150):
                                if worker.poll() is not None:
                                    raise RuntimeError("worker exited before signed heartbeat")
                                db_uri = (Path(directory) / "control.sqlite").as_uri() + "?mode=ro"
                                with sqlite3.connect(db_uri, uri=True, timeout=1) as db:
                                    count = db.execute(
                                        "SELECT COUNT(*) FROM node_heartbeat_nonces WHERE node_id = ?",
                                        (a["node_id"],),
                                    ).fetchone()[0]
                                if count > 0:
                                    break
                                time.sleep(0.2)
                            else:
                                raise RuntimeError("worker did not send signed heartbeat")
                        finally:
                            worker.terminate()
                            try:
                                worker.wait(timeout=5)
                            except subprocess.TimeoutExpired:
                                worker.kill()
                                worker.wait(timeout=5)
                heartbeat_a = f"/v1/nodes/{a['node_id']}/heartbeat"
                heartbeat_b = f"/v1/nodes/{b['node_id']}/heartbeat"
                expect(204, "POST", heartbeat_a, a["token"])
                expect(204, "POST", heartbeat_b, b["token"])
                expect(401, "POST", heartbeat_a, b["token"])
                expect(401, "POST", heartbeat_b, a["token"])
                expect(401, "POST", f"/v1/nodes/{a['node_id']}/revoke", b["token"])
                if signed:
                    def signature(node, timestamp=None):
                        timestamp = int(time.time()) if timestamp is None else timestamp
                        nonce = str(uuid.uuid4())
                        message = f"fusionpanel-node-heartbeat-v1\n{node['node_id']}\n{timestamp}\n{nonce}\n"
                        digest = hmac.new(node["token"].encode(), message.encode(), hashlib.sha256).hexdigest()
                        return {"x-node-timestamp": str(timestamp), "x-node-nonce": nonce, "x-node-signature": digest}

                    signed_a = f"/v1/nodes/{a['node_id']}/signed-heartbeat"
                    signed_b = f"/v1/nodes/{b['node_id']}/signed-heartbeat"
                    headers_a = signature(a)
                    expect(401, "POST", signed_a, a["token"])
                    expect(204, "POST", signed_a, a["token"], extra_headers=headers_a)
                    expect(401, "POST", signed_a, a["token"], extra_headers=headers_a)
                    expect(401, "POST", signed_b, a["token"], extra_headers=signature(a))
                    expect(401, "POST", signed_b, b["token"], extra_headers=signature(a))
                    tampered = signature(a)
                    tampered["x-node-signature"] = "0" * 64
                    expect(401, "POST", signed_a, a["token"], extra_headers=tampered)
                    expect(401, "POST", signed_a, a["token"], extra_headers=signature(a, int(time.time()) - 120))
                    expect(204, "POST", signed_b, b["token"], extra_headers=signature(b))
                    # Prepare a fresh valid signature before revocation.
                    after_revoke = signature(a)
                revoked = expect(200, "POST", f"/v1/nodes/{a['node_id']}/revoke", admin)
                if revoked["revoked"] is not True:
                    raise RuntimeError("revocation not confirmed")
                if signed:
                    expect(401, "POST", signed_a, a["token"], extra_headers=after_revoke)
                    expect(204, "POST", signed_b, b["token"], extra_headers=signature(b))
                expect(401, "POST", heartbeat_a, a["token"])
                expect(401, "POST", "/v1/jobs/claim", a["token"], {"node_id": a["node_id"]})
                expect(204, "POST", heartbeat_b, b["token"])
                expect(409, "POST", "/v1/nodes/register", admin, {"name": "fixture-a"})
                listing = expect(200, "GET", "/v1/nodes", admin)
                states = {n["node_id"]: n["state"] for n in listing["nodes"]}
                if states.get(a["node_id"]) != "revoked" or states.get(b["node_id"]) != "online":
                    raise RuntimeError("unexpected persisted node states")
                if a["token"] in json.dumps(listing) or b["token"] in json.dumps(listing):
                    raise RuntimeError("node listing exposed a credential")
            finally:
                process.terminate()
                try:
                    process.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    process.kill()
                    process.wait(timeout=5)
    if not signed:
        print("PASS: real loopback API, two bearer identities, cross-identity rejection, revocation and isolation")


if __name__ == "__main__":
    main()
