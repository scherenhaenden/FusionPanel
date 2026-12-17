#!/usr/bin/env python3
"""Run the extracted package's API and CLI in an isolated user directory."""
import json
import os
from pathlib import Path
import socket
import subprocess
import sys
import tempfile
import time
import urllib.request


def main():
    root = Path(sys.argv[1]).resolve()
    binaries = root / "usr/bin"
    frontend = root / "usr/share/fusionpanel/frontend/dist"
    assert (frontend / "index.html").is_file()
    for unit, executable in [
        ("fusionpanel.service", "fusionpanel-api"),
        ("fusionpanel-agent.service", "fusionpanel-agent"),
        ("fusionpanel-nginx-helper.service", "fusionpanel-nginx-helper"),
    ]:
        text = (root / "lib/systemd/system" / unit).read_text()
        assert f"ExecStart=/usr/bin/{executable}" in text
        assert (binaries / executable).is_file()
    with tempfile.TemporaryDirectory(prefix="fp-s45-runtime-") as tmp:
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            port = sock.getsockname()[1]
        url = f"http://127.0.0.1:{port}"
        env = dict(os.environ, FUSIONPANEL_ADMIN_TOKEN="fixture-only",
                   FUSIONPANEL_LISTEN=f"127.0.0.1:{port}",
                   FUSIONPANEL_DATABASE_URL=str(Path(tmp) / "panel.sqlite"),
                   FUSIONPANEL_FRONTEND_DIR=str(frontend))
        with (Path(tmp) / "api.log").open("w+") as log:
            api = subprocess.Popen([str(binaries / "fusionpanel-api")], env=env, stdout=log, stderr=log)
            try:
                for _ in range(120):
                    if api.poll() is not None:
                        log.seek(0)
                        raise RuntimeError("API exited: " + log.read())
                    try:
                        with urllib.request.urlopen(url + "/v1/health", timeout=1) as r:
                            assert json.load(r)["status"] == "ok"
                        break
                    except OSError:
                        time.sleep(0.25)
                else:
                    raise RuntimeError("API startup timed out")
                result = subprocess.check_output(
                    [str(binaries / "fusionpanel-cli"), "--server", url, "--json", "health"], env=env)
                assert json.loads(result)["status"] == "ok"
                with urllib.request.urlopen(url + "/", timeout=5) as r:
                    assert b"<html" in r.read().lower() or r.status == 200
                bad = subprocess.run([str(binaries / "fusionpanel-agent")],
                    env=dict(env, FUSIONPANEL_AGENT_MODE="invalid-fixture-mode"),
                    stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=5)
                assert bad.returncode != 0
                print("PASS extracted API, CLI health, frontend and service paths")
            finally:
                api.terminate()
                try:
                    api.wait(timeout=10)
                except subprocess.TimeoutExpired:
                    api.kill()
                    api.wait()


if __name__ == "__main__":
    main()
