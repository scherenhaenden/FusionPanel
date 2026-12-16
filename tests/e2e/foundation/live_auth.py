#!/usr/bin/env python3
"""Exercise the real API, CLI and persisted session store on loopback."""

import http.client
import json
import os
from pathlib import Path
import secrets
import socket
import subprocess
import tempfile
import time


def main():
    api = Path(os.environ["FUSIONPANEL_API_BINARY"]).resolve()
    cli = Path(os.environ["FUSIONPANEL_CLI_BINARY"]).resolve()
    env = {k: v for k, v in os.environ.items() if not k.startswith("FUSIONPANEL_")}
    env["NO_PROXY"] = "127.0.0.1,localhost"
    token = secrets.token_hex(32)
    with tempfile.TemporaryDirectory(prefix="fp-s42-auth-") as directory:
        database = str(Path(directory) / "panel.sqlite")
        bootstrap = subprocess.run(
            [cli, "--json", "bootstrap", "operator", "--database-url", database,
             "--username", "fixture-operator"],
            env=env, capture_output=True, check=True, timeout=30,
        )
        operator = json.loads(bootstrap.stdout)
        password = operator["password"]
        assert password and operator["tenant_id"]
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            port = sock.getsockname()[1]
        url = f"http://127.0.0.1:{port}"
        server_env = dict(env, FUSIONPANEL_ADMIN_TOKEN=token,
                          FUSIONPANEL_DATABASE_URL=database,
                          FUSIONPANEL_LISTEN=f"127.0.0.1:{port}",
                          FUSIONPANEL_COOKIE_SECURE="false")

        def request(method, path, body=None, cookie=None):
            conn = http.client.HTTPConnection("127.0.0.1", port, timeout=3)
            headers = {}
            if body is not None:
                headers["Content-Type"] = "application/json"
            if cookie:
                headers["Cookie"] = cookie
            try:
                conn.request(method, path, json.dumps(body) if body is not None else None, headers)
                response = conn.getresponse()
                return response.status, dict(response.getheaders()), response.read()
            finally:
                conn.close()

        def start():
            child = subprocess.Popen([api], env=server_env, stdout=subprocess.DEVNULL,
                                     stderr=subprocess.DEVNULL)
            deadline = time.monotonic() + 15
            while time.monotonic() < deadline:
                if child.poll() is not None:
                    raise RuntimeError("API exited during startup")
                try:
                    if request("GET", "/v1/health")[0] == 200:
                        return child
                except OSError:
                    pass
                time.sleep(0.1)
            child.kill()
            child.wait()
            raise RuntimeError("API did not become healthy")

        def stop(child):
            child.terminate()
            try:
                child.wait(timeout=10)
            except subprocess.TimeoutExpired:
                child.kill()
                child.wait()

        def cli_status(command, credential=None):
            cli_env = env.copy()
            if credential:
                cli_env["FUSIONPANEL_TOKEN"] = credential
            return subprocess.run([cli, "--server", url, command], env=cli_env,
                                  capture_output=True, timeout=10).returncode

        child = start()
        try:
            assert cli_status("health") == 0
            assert cli_status("capabilities") != 0
            assert cli_status("capabilities", "invalid-fixture-token") != 0
            assert cli_status("capabilities", token) == 0
            assert request("GET", "/v1/auth/me")[0] == 401
            assert request("POST", "/v1/auth/login",
                           {"username": operator["username"], "password": "invalid"})[0] == 401
            status, headers, _ = request("POST", "/v1/auth/login",
                                         {"username": operator["username"], "password": password})
            assert status == 200
            cookie = headers["set-cookie"].split(";", 1)[0]
            assert cookie.startswith("SESSION_ID=")
            status, _, body = request("GET", "/v1/auth/me", cookie=cookie)
            assert status == 200 and json.loads(body)["user_id"] == operator["user_id"]
            stop(child)
            child = start()
            assert request("GET", "/v1/auth/me", cookie=cookie)[0] == 200
            assert request("POST", "/v1/auth/logout", cookie=cookie)[0] == 200
            assert request("GET", "/v1/auth/me", cookie=cookie)[0] == 401
            assert request("POST", "/v1/auth/refresh", cookie=cookie)[0] == 401
            print("PASS: real CLI exit codes, login denial, persistent session and revoked replay")
        finally:
            if child.poll() is None:
                stop(child)


if __name__ == "__main__":
    main()
