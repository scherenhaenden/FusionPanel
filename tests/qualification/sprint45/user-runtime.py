#!/usr/bin/env python3
"""Exercise an extracted package with a real unprivileged systemd user manager."""
import json
import os
from pathlib import Path
import shutil
import socket
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.request
import uuid

ROOT = Path(__file__).resolve().parents[2]


def run(args, env, timeout=30, **kwargs):
    return subprocess.run(args, env=env, timeout=timeout, check=True, **kwargs)


def manager_available(env):
    try:
        result = subprocess.run(
            ["systemctl", "--user", "show", "--property=Version", "--value"],
            env=env, timeout=5, capture_output=True, text=True,
        )
        return result.returncode == 0 and bool(result.stdout.strip())
    except (OSError, subprocess.TimeoutExpired):
        return False


def delegated_cgroup():
    try:
        line = next(s for s in Path("/proc/self/cgroup").read_text().splitlines() if s.startswith("0::"))
        path = Path("/sys/fs/cgroup") / line[3:].lstrip("/")
        return path.is_dir() and os.access(path, os.W_OK)
    except (OSError, StopIteration):
        return False


def wait_health(url, env, unit):
    for _ in range(120):
        try:
            with urllib.request.urlopen(url + "/v1/health", timeout=1) as response:
                if json.load(response)["status"] == "ok":
                    return
        except (OSError, ValueError):
            pass
        status = subprocess.run(["systemctl", "--user", "is-active", "--quiet", unit],
                                env=env, timeout=5)
        if status.returncode:
            raise RuntimeError("user service exited before health check")
        time.sleep(0.25)
    raise RuntimeError("user service health timed out")


def exercise(base, env):
    run(["bash", "tests/qualification/sprint45/build-user-package.sh", str(base)],
        env, timeout=2100, cwd=ROOT)
    packages = list((base / "out").glob("*.deb"))
    if len(packages) != 1:
        raise RuntimeError("expected exactly one package")
    extracted = base / "extracted"
    run(["dpkg-deb", "--extract", str(packages[0]), str(extracted)], env)
    binaries = extracted / "usr/bin"
    unit_text = (extracted / "lib/systemd/system/fusionpanel.service").read_text()
    if "ExecStart=/usr/bin/fusionpanel-api" not in unit_text:
        raise RuntimeError("unexpected packaged API unit")
    frontend = extracted / "usr/share/fusionpanel/frontend/dist"
    if not (frontend / "index.html").is_file():
        raise RuntimeError("packaged frontend missing")
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    url = f"http://127.0.0.1:{port}"
    unit = "fp-s45-" + uuid.uuid4().hex + ".service"
    command = [
        "systemd-run", "--user", "--collect", "--unit=" + unit,
        "--property=Type=exec", "--property=DefaultDependencies=no",
        "--setenv=FUSIONPANEL_ADMIN_TOKEN=fixture-only",
        f"--setenv=FUSIONPANEL_LISTEN=127.0.0.1:{port}",
        f"--setenv=FUSIONPANEL_DATABASE_URL={base / 'panel.sqlite'}",
        f"--setenv=FUSIONPANEL_FRONTEND_DIR={frontend}",
        "--", str(binaries / "fusionpanel-api"),
    ]
    try:
        run(command, env)
        wait_health(url, env, unit)
        first = subprocess.check_output(["systemctl", "--user", "show", unit,
                                         "--property=MainPID", "--value"], env=env, timeout=5).strip()
        if not first.isdigit() or int(first) <= 1:
            raise RuntimeError("missing systemd service PID")
        result = run([str(binaries / "fusionpanel-cli"), "--server", url, "--json", "health"],
                     env, capture_output=True, text=True)
        if json.loads(result.stdout)["status"] != "ok":
            raise RuntimeError("CLI health failed")
        with urllib.request.urlopen(url + "/", timeout=5) as response:
            if b"<html" not in response.read().lower():
                raise RuntimeError("packaged frontend not served")
        run(["systemctl", "--user", "restart", unit], env)
        wait_health(url, env, unit)
        second = subprocess.check_output(["systemctl", "--user", "show", unit,
                                          "--property=MainPID", "--value"], env=env, timeout=5).strip()
        if not second.isdigit() or second == first or int(second) <= 1:
            raise RuntimeError("systemd restart did not replace the API process")
        run(["systemctl", "--user", "stop", unit], env)
        active = subprocess.run(["systemctl", "--user", "is-active", "--quiet", unit], env=env, timeout=5)
        if active.returncode == 0:
            raise RuntimeError("service still active after stop")
        print("PASS: extracted package API under real user systemd, CLI health, frontend, restart and stop")
    finally:
        subprocess.run(["systemctl", "--user", "stop", unit], env=env, timeout=15, check=False)
        subprocess.run(["systemctl", "--user", "reset-failed", unit], env=env, timeout=15, check=False)


def main():
    if os.getuid() == 0:
        raise RuntimeError("qualification must run unprivileged")
    env = dict(os.environ)
    env = {k: v for k, v in env.items() if not k.startswith("FUSIONPANEL_")}
    with tempfile.TemporaryDirectory(prefix="fp-s45-user-", dir=os.environ.get("FP_S45_SCRATCH")) as tmp:
        base = Path(tmp).resolve()
        manager = None
        log = None
        try:
            if not manager_available(env):
                print("Existing user manager unavailable; checking private manager prerequisites.", flush=True)
                if not delegated_cgroup():
                    raise RuntimeError("BLOCKED: no user manager and current cgroup is not writable/delegated")
                systemd = shutil.which("systemd") or next(
                    (p for p in ("/usr/lib/systemd/systemd", "/lib/systemd/systemd") if os.access(p, os.X_OK)), None)
                if not systemd or not Path("/run/systemd/system").is_dir():
                    raise RuntimeError("BLOCKED: systemd user manager prerequisites unavailable")
                runtime = base / "runtime"
                units = base / "units"
                empty = base / "empty"
                for directory in (runtime, units, empty):
                    directory.mkdir(mode=0o700)
                (units / "fp-qualification.target").write_text(
                    "[Unit]\nDescription=Private qualification target\nDefaultDependencies=no\n")
                env.pop("DBUS_SESSION_BUS_ADDRESS", None)
                home = base / "home"
                home.mkdir(mode=0o700)
                env.update(HOME=str(home), XDG_CONFIG_HOME=str(home / ".config"),
                           XDG_DATA_HOME=str(home / ".local/share"), XDG_RUNTIME_DIR=str(runtime), SYSTEMD_UNIT_PATH=str(units),
                           SYSTEMD_GENERATOR_PATH=str(empty), SYSTEMD_ENVIRONMENT_GENERATOR_PATH=str(empty))
                log = (base / "manager.log").open("w+")
                manager = subprocess.Popen([systemd, "--user", "--unit=fp-qualification.target"],
                                           env=env, stdout=log, stderr=log)
                for _ in range(100):
                    if manager.poll() is not None or manager_available(env):
                        break
                    time.sleep(0.1)
                if not manager_available(env):
                    log.flush()
                    log.seek(0)
                    print(log.read()[-3000:], file=sys.stderr)
                    raise RuntimeError("BLOCKED: private unprivileged systemd user manager failed to start")
                print("Private systemd user manager started.", flush=True)
            else:
                print("Existing systemd user manager available.", flush=True)
            exercise(base, env)
        finally:
            if manager and manager.poll() is None:
                subprocess.run(["systemctl", "--user", "exit"], env=env, timeout=10, check=False)
                try:
                    manager.wait(timeout=10)
                except subprocess.TimeoutExpired:
                    manager.terminate()
                    try:
                        manager.wait(timeout=5)
                    except subprocess.TimeoutExpired:
                        manager.kill()
                        manager.wait(timeout=5)
            if log:
                log.close()


if __name__ == "__main__":
    main()
