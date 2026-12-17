#!/usr/bin/env python3
"""Exercise real FPM, Nginx and the production HTTP rate driver in private paths."""
import http.client
import json
import os
from pathlib import Path
import signal
import socket
import subprocess
import sys
import time

root = Path(sys.argv[1]).resolve()
fixture = Path(__file__).resolve().parent
fpm = os.environ["FP_PHP_FPM"]
nginx = os.environ["FP_NGINX_BIN"]
harness = os.environ["FP_RATE_HARNESS"]
children = []
logs = []


def start(command, name):
    log = (root / (name + ".stderr")).open("wb")
    logs.append(log)
    child = subprocess.Popen(command, stdin=subprocess.DEVNULL, stdout=log,
                             stderr=log, start_new_session=True)
    children.append(child)
    return child


def wait_for(predicate, child):
    deadline = time.monotonic() + 25
    while time.monotonic() < deadline:
        if child.poll() is not None:
            raise RuntimeError(f"fixture process exited: {child.returncode}")
        if predicate():
            return
        time.sleep(0.1)
    raise RuntimeError("fixture readiness timed out")


def request(port, host, path):
    conn = http.client.HTTPConnection("127.0.0.1", port, timeout=25)
    try:
        conn.request("GET", path, headers={"Host": host, "Connection": "close"})
        response = conn.getresponse()
        data = response.read()
        if response.status != 200:
            raise RuntimeError(f"HTTP status {response.status}")
        return data
    finally:
        conn.close()


def main():
    sites = root / "sites"
    sites.mkdir()
    for uid, other, label in ((1001, 1002, "a"), (1002, 1001, "b")):
        site = sites / f"site-{uid}"
        site.mkdir()
        (site / "private.txt").write_text(f"tenant-{label}")
        (site / "cross-link").symlink_to(sites / f"site-{other}" / "private.txt")
        (site / "index.php").write_text(
            "<?php "
            "$own = file_get_contents(__DIR__ . '/private.txt'); "
            f"$cross = @file_get_contents(__DIR__ . '/../site-{other}/private.txt'); "
            "$link = @file_get_contents(__DIR__ . '/cross-link'); "
            "$widen = @ini_set('open_basedir', '/'); "
            "echo json_encode([$own, $cross === false, $link === false, $widen === false]);"
        )
        # The production exporter omits identity switching for unprivileged
        # masters. Only fixture paths and per-process PID locations are changed.
        config = (root / "rendered" / f"site-{uid}.conf").read_text()
        assert f"/fixture/sites/site-{uid}" in config
        config = config.replace(f"/fixture/sites/site-{uid}", str(site))
        config = config.replace("/tmp/fpm.pid", str(root / f"fpm-{uid}.pid"))
        conf = root / f"fpm-{uid}.conf"
        conf.write_text(config)
        child = start([fpm, "-n", "-F", "-y", str(conf)], f"fpm-{uid}")
        wait_for(lambda: (site / "fpm.sock").exists(), child)

    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    (root / "rate.conf").write_text("# initial rate\n")
    (root / "invalid-context.conf").write_text("# preserved on rollback\n")
    (root / "download.bin").write_bytes(b"x" * 98304)
    template = (fixture / "nginx.conf.template").read_text()
    conf = root / "nginx.conf"
    conf.write_text(template.replace("@ROOT@", str(root)).replace("@PORT@", str(port)))
    wrapper = root / "bin"
    wrapper.mkdir()
    script = wrapper / "nginx"
    script.write_text(
        '#!/bin/sh\n'
        'case "$*" in "-t"|"-s reload") ;; *) exit 2;; esac\n'
        'exec "$FP_NGINX_BIN" -p "$FP_NGINX_PREFIX/" -c "$FP_NGINX_CONFIG" "$@"\n'
    )
    script.chmod(0o700)
    env = dict(os.environ, FP_NGINX_PREFIX=str(root), FP_NGINX_CONFIG=str(conf),
               PATH=str(wrapper) + os.pathsep + os.environ["PATH"])
    child = start([nginx, "-p", str(root) + "/", "-c", str(conf), "-g", "daemon off;"], "nginx")

    def ready():
        try:
            return json.loads(request(port, "tenant-a.test", "/index.php"))[0] == "tenant-a"
        except (OSError, http.client.HTTPException):
            return False

    wait_for(ready, child)
    for label in ("a", "b"):
        actual = json.loads(request(port, f"tenant-{label}.test", "/index.php"))
        assert actual == [f"tenant-{label}", True, True, True], actual
    print("PASS real Nginx/FPM domain routing and open_basedir boundaries", flush=True)

    result = subprocess.run([harness, str(root / "rate.conf"), "16384"], env=env,
                            capture_output=True, text=True, timeout=30)
    assert result.returncode == 0, result.stderr
    assert (root / "rate.conf").read_text() == "limit_rate 16384;\n"
    time.sleep(1)
    begin = time.monotonic()
    data = request(port, "tenant-a.test", "/download")
    elapsed = time.monotonic() - begin
    assert data == b"x" * 98304
    assert elapsed >= 3, f"HTTP rate limit not observed: {elapsed:.2f}s"
    print(f"PASS production rate driver, real reload and 96 KiB response in {elapsed:.2f}s", flush=True)

    invalid = root / "invalid-context.conf"
    previous = invalid.read_bytes()
    result = subprocess.run([harness, str(invalid), "1024"], env=env,
                            capture_output=True, text=True, timeout=30)
    assert result.returncode != 0, "invalid nginx context unexpectedly accepted"
    assert "restored configuration validated and reload requested" in result.stderr, result.stderr
    assert invalid.read_bytes() == previous, "failed to restore previous include"
    subprocess.run([nginx, "-p", str(root) + "/", "-c", str(conf), "-t"],
                   check=True, timeout=15, capture_output=True)
    assert json.loads(request(port, "tenant-b.test", "/index.php"))[0] == "tenant-b"
    print("PASS rejected invalid context, restored include and verified live service", flush=True)


try:
    main()
except BaseException:
    for log in sorted(root.glob("*.stderr")) + sorted(root.glob("nginx.log")):
        print(f"--- {log.name} (tail) ---", file=sys.stderr)
        print("\n".join(log.read_text(errors="replace").splitlines()[-25:]), file=sys.stderr)
    raise
finally:
    for child in reversed(children):
        try:
            os.killpg(child.pid, signal.SIGTERM)
        except ProcessLookupError:
            pass
        try:
            child.wait(timeout=5)
        except subprocess.TimeoutExpired:
            os.killpg(child.pid, signal.SIGKILL)
            child.wait(timeout=5)
    for log in logs:
        log.close()
