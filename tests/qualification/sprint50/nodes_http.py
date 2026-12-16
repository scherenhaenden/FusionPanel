#!/usr/bin/env python3
"""Exercise the actual API's node bearer authentication on loopback.

This does not qualify signed RPC. The API currently uses per-node bearer tokens.
"""

import json
import os
from pathlib import Path
import secrets
import socket
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.request


def main():
    if len(sys.argv) != 2:
        raise SystemExit("usage: nodes_http.py /absolute/path/to/fusionpanel-api")
    binary = Path(sys.argv[1])
    if not binary.is_absolute() or not binary.is_file():
        raise SystemExit("BLOCKED: API executable is required")

    # The API accepts a listen address, not an inherited socket. A port collision
    # fails startup instead of falling back to a different service.
    with socket.socket() as reservation:
        reservation.bind(("127.0.0.1", 0))
        port = reservation.getsockname()[1]
    admin = secrets.token_hex(32)
    opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))

    def request(method, path, token, body=None):
        data = None if body is None else json.dumps(body).encode()
        req = urllib.request.Request(
            f"http://127.0.0.1:{port}{path}",
            data=data,
            headers={"Authorization": f"Bearer {token}", "Content-Type": "application/json"},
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

    def expect(status, method, path, token, body=None):
        actual, payload = request(method, path, token, body)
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
                heartbeat_a = f"/v1/nodes/{a['node_id']}/heartbeat"
                heartbeat_b = f"/v1/nodes/{b['node_id']}/heartbeat"
                expect(204, "POST", heartbeat_a, a["token"])
                expect(204, "POST", heartbeat_b, b["token"])
                expect(401, "POST", heartbeat_a, b["token"])
                expect(401, "POST", heartbeat_b, a["token"])
                expect(401, "POST", f"/v1/nodes/{a['node_id']}/revoke", b["token"])
                revoked = expect(200, "POST", f"/v1/nodes/{a['node_id']}/revoke", admin)
                if revoked["revoked"] is not True:
                    raise RuntimeError("revocation not confirmed")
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
    print("PASS: real loopback API, two bearer identities, cross-identity rejection, revocation and isolation")
    print("BLOCKED: signed node RPC is not implemented by these API routes")


if __name__ == "__main__":
    main()
