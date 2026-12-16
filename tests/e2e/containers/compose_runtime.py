#!/usr/bin/env python3
"""Hosted-only real API, agent, Docker Compose and HTTP acceptance."""
import json
import os
import pathlib
import shutil
import signal
import socket
import subprocess
import tempfile
import time
import urllib.error
import urllib.request
import uuid

ROOT = pathlib.Path(__file__).resolve().parents[3]
TARGET = pathlib.Path(os.environ["CARGO_TARGET_DIR"]) / "debug"
OPENER = urllib.request.build_opener(urllib.request.ProxyHandler({}))
RUN = uuid.uuid4().hex[:12]
TOKEN = uuid.uuid4().hex + uuid.uuid4().hex
processes = []
owned_images = []
registry = None
stack = None
tenant = None


def command(args, timeout=60, **kwargs):
    result = subprocess.run(args, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                            timeout=timeout, check=False, **kwargs)
    if result.returncode:
        # Commands can contain fixture credentials. Never print their arguments/output.
        raise RuntimeError(f"{pathlib.Path(args[0]).name} failed with status {result.returncode}")
    return result.stdout.decode()


def free_port():
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        return sock.getsockname()[1]


def request(path, method="GET", body=None, key=None, tenant_id=None, auth=True):
    headers = {"Content-Type": "application/json"}
    if auth:
        headers["Authorization"] = "Bearer " + TOKEN
        if tenant_id or tenant:
            headers["X-FusionPanel-Tenant-ID"] = tenant_id or tenant
    if key:
        headers["Idempotency-Key"] = key
    data = None if body is None else json.dumps(body).encode()
    req = urllib.request.Request(f"http://127.0.0.1:{api_port}{path}", data=data,
                                 headers=headers, method=method)
    try:
        with OPENER.open(req, timeout=10) as res:
            raw = res.read()
            return res.status, json.loads(raw) if raw else None
    except urllib.error.HTTPError as error:
        return error.code, None


def wait_state(expected, seconds=100):
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        status, data = request(f"/v1/containers/compose/stacks/{stack}")
        if status != 200:
            raise RuntimeError(f"Stack lookup returned {status}")
        state = data["stack"]["state"]
        if state == expected:
            return
        if state == "reconciliation_required":
            raise RuntimeError("Agent reported Compose reconciliation required")
        time.sleep(1)
    raise RuntimeError(f"Timed out waiting for {expected}")


def wait_http(port, expected):
    deadline = time.monotonic() + 30
    while time.monotonic() < deadline:
        try:
            with OPENER.open(f"http://127.0.0.1:{port}/", timeout=2) as res:
                if res.read() == expected:
                    return
        except (OSError, urllib.error.URLError):
            pass
        time.sleep(.5)
    raise RuntimeError("Workload HTTP probe failed")


def assert_port_closed(port):
    with socket.socket() as sock:
        sock.settimeout(2)
        if sock.connect_ex(("127.0.0.1", port)) == 0:
            raise RuntimeError("Workload port remains open")


def spawn(args, env, log):
    handle = open(log, "wb")
    try:
        child = subprocess.Popen(args, env=env, stdout=handle, stderr=subprocess.STDOUT,
                                 start_new_session=True)
    finally:
        handle.close()
    processes.append(child)
    return child


def main():
    global registry, stack, tenant, api_port
    if os.environ.get("RUNNER_ENVIRONMENT") != "github-hosted":
        raise RuntimeError("This acceptance fixture is restricted to GitHub-hosted runners")
    command(["docker", "compose", "version"])
    command(["docker", "info"])
    with tempfile.TemporaryDirectory(prefix="fp-s45-compose-") as tmp:
        tmp = pathlib.Path(tmp)
        try:
            db = str(tmp / "panel.db")
            boot = json.loads(command([str(TARGET / "fusionpanel-cli"), "--json", "bootstrap",
                                       "operator", "--database-url", db, "--username", "s45test",
                                       "--password", "Synthetic-Compose-Only-123!"]))
            tenant = boot["tenant_id"]
            other = json.loads(command([str(TARGET / "fusionpanel-cli"), "--json", "bootstrap",
                                        "operator", "--database-url", db, "--username", "s45other",
                                        "--password", "Synthetic-Compose-Only-123!"]))["tenant_id"]
            api_port = free_port()
            env = dict(os.environ, FUSIONPANEL_DATABASE_URL=db, FUSIONPANEL_ADMIN_TOKEN=TOKEN,
                       FUSIONPANEL_LISTEN=f"127.0.0.1:{api_port}", FUSIONPANEL_COOKIE_SECURE="false",
                       NO_PROXY="127.0.0.1,localhost", no_proxy="127.0.0.1,localhost")
            api = spawn([str(TARGET / "fusionpanel-api")], env, tmp / "api.log")
            deadline = time.monotonic() + 30
            while time.monotonic() < deadline:
                if api.poll() is not None:
                    raise RuntimeError("API exited during startup")
                try:
                    if request("/v1/health", auth=False)[0] == 200:
                        break
                except OSError:
                    pass
                time.sleep(.5)
            else:
                raise RuntimeError("API did not start")
            status, node = request("/v1/nodes/register", "POST", {"name": f"s45-{RUN}", "scope": "web"})
            if status != 201:
                raise RuntimeError(f"Node registration returned {status}")
            agent_env = dict(env, FUSIONPANEL_AGENT_MODE="http",
                             FUSIONPANEL_API_URL=f"http://127.0.0.1:{api_port}",
                             FUSIONPANEL_NODE_ID=node["node_id"], FUSIONPANEL_NODE_TOKEN=node["token"])
            agent_env.pop("FUSIONPANEL_ADMIN_TOKEN", None)
            spawn([str(TARGET / "fusionpanel-agent")], agent_env, tmp / "agent.log")

            registry_name = "fp-s45-reg-" + RUN
            registry = command(["docker", "run", "--detach", "--name", registry_name,
                                "--label", "fusionpanel.e2e=" + RUN,
                                "--read-only", "--tmpfs", "/var/lib/registry:rw,size=128m",
                                "--memory", "256m", "--cpus", "0.5", "--pids-limit", "64",
                                "--publish", "127.0.0.1::5000", "registry:2.8.3"], timeout=180).strip()
            address = command(["docker", "port", registry, "5000/tcp"]).strip()
            if not address.startswith("127.0.0.1:"):
                raise RuntimeError("Registry is not bound to loopback")
            local = address + "/fp-s45-" + RUN + ":test"
            ctx = tmp / "image"
            ctx.mkdir()
            (ctx / "app.c").write_text(r'''
#include <arpa/inet.h>
#include <signal.h>
#include <stdio.h>
#include <string.h>
#include <sys/socket.h>
#include <unistd.h>
int main(void) {
    signal(SIGPIPE, SIG_IGN);
    int s = socket(AF_INET, SOCK_STREAM, 0), yes = 1;
    setsockopt(s, SOL_SOCKET, SO_REUSEADDR, &yes, sizeof(yes));
    struct sockaddr_in a = {0};
    a.sin_family = AF_INET; a.sin_port = htons(8080); a.sin_addr.s_addr = htonl(INADDR_ANY);
    if (bind(s, (struct sockaddr *)&a, sizeof(a)) || listen(s, 16)) return 1;
    for (;;) {
        int c = accept(s, 0, 0);
        if (c < 0) continue;
        char buf[1024] = {0}; (void)read(c, buf, sizeof(buf)-1);
        char body[64] = "compose-real-ok";
        if (!strncmp(buf, "GET /data ", 10)) {
            int count = 0;
            FILE *f = fopen("/data/count", "r+");
            if (!f) { close(c); continue; }
            (void)fscanf(f, "%d", &count);
            rewind(f); fprintf(f, "%d", ++count); fclose(f);
            snprintf(body, sizeof(body), "count=%d", count);
        }
        char response[256];
        snprintf(response, sizeof(response), "HTTP/1.1 200 OK\r\nContent-Length: %zu\r\nConnection: close\r\n\r\n%s", strlen(body), body);
        (void)write(c, response, strlen(response)); close(c);
    }
}
''')
            (ctx / "data").mkdir(mode=0o770)
            (ctx / "data" / "count").write_text("0")
            (ctx / "Dockerfile").write_text("FROM scratch\nCOPY app /app\nCOPY --chown=65534:65534 data /data\nCMD [\"/app\"]\n")
            command(["gcc", "-static", "-O2", "-o", str(ctx / "app"), str(ctx / "app.c")])
            owned_images.append(local)
            command(["docker", "build", "--tag", local, str(ctx)], timeout=120)
            command(["docker", "push", local], timeout=120)
            digests = json.loads(command(["docker", "image", "inspect", local]))[0]["RepoDigests"]
            image = next((d for d in digests if d.startswith(address + "/fp-s45-" + RUN + "@sha256:")), None)
            if not image:
                raise RuntimeError("Registry digest was not recorded")
            owned_images.append(image)
            port = free_port()
            yaml = (f"services:\n  web:\n    image: {image}\n    ports:\n"
                    f'      - "127.0.0.1:{port}:8080"\n  worker:\n    image: {image}\n')
            body = {"name": "s45-" + RUN, "node_id": node["node_id"], "compose_yaml": yaml}
            status, created = request("/v1/containers/compose/stacks", "POST", body)
            if status != 201:
                raise RuntimeError(f"Stack creation returned {status}")
            stack = created["stack"]["id"]
            base = f"/v1/containers/compose/stacks/{stack}"
            if request(base + "/deploy", "POST", key="wrong-tenant", tenant_id=other)[0] != 404:
                raise RuntimeError("Cross-tenant operation was not rejected")
            if request(base + "/deploy", "POST", key="unauth", auth=False)[0] != 401:
                raise RuntimeError("Unauthenticated operation was not rejected")
            status, first = request(base + "/deploy", "POST", key="deploy-" + RUN)
            if status != 202:
                raise RuntimeError(f"Deploy returned {status}")
            status, replay = request(base + "/deploy", "POST", key="deploy-" + RUN)
            if status != 202 or first["job"]["id"] != replay["job"]["id"]:
                raise RuntimeError("Deploy idempotency failed")
            wait_state("running")
            wait_http(port, b"compose-real-ok")
            filt = "label=fusionpanel.compose.stack=" + stack
            ids = command(["docker", "ps", "-q", "--filter", filt]).split()
            if len(ids) != 2:
                raise RuntimeError("Expected two running owned containers")
            for item in json.loads(command(["docker", "container", "inspect", *ids])):
                host = item["HostConfig"]
                if (host["Privileged"] or not host["ReadonlyRootfs"] or host["CapDrop"] != ["ALL"]
                        or item["Config"]["User"] != "65534:65534" or item["Mounts"]):
                    raise RuntimeError("Container isolation settings differ from policy")
            if request(base, "DELETE")[0] != 409:
                raise RuntimeError("Deleting active stack was not rejected")
            if request(base + "/stop", "POST", key="stop-" + RUN)[0] != 202:
                raise RuntimeError("Stop was not queued")
            wait_state("stopped")
            assert_port_closed(port)
            if request(base + "/deploy", "POST", key="restart-" + RUN)[0] != 202:
                raise RuntimeError("Restart was not queued")
            wait_state("running")
            wait_http(port, b"compose-real-ok")
            if request(base + "/remove", "POST", key="remove-" + RUN)[0] != 202:
                raise RuntimeError("Remove was not queued")
            wait_state("removed")
            assert_port_closed(port)
            if command(["docker", "ps", "-a", "-q", "--filter", filt]).strip():
                raise RuntimeError("Owned containers remain after removal")
            if request(base, "DELETE")[0] != 204:
                raise RuntimeError("Definition deletion failed")
            # Exercise actual non-root writes to a managed named volume.
            port = free_port()
            yaml = (f"services:\n  web:\n    image: {image}\n    ports:\n"
                    f'      - "127.0.0.1:{port}:8080"\n    volumes:\n'
                    "      - data:/data\nvolumes:\n  data:\n")
            status, created = request("/v1/containers/compose/stacks", "POST",
                                      {"name": "data-" + RUN, "node_id": node["node_id"], "compose_yaml": yaml})
            if status != 201:
                raise RuntimeError(f"Stateful stack creation returned {status}")
            stack = created["stack"]["id"]
            base = f"/v1/containers/compose/stacks/{stack}"
            confirm = {"confirm_stack_id": stack}
            if request(base + "/deploy", "POST", key="data-deploy-" + RUN)[0] != 202:
                raise RuntimeError("Stateful deployment was not queued")
            wait_state("running")
            wait_http(port, b"compose-real-ok")
            def counter(expected):
                with OPENER.open(f"http://127.0.0.1:{port}/data", timeout=5) as res:
                    if res.read() != f"count={expected}".encode():
                        raise RuntimeError("Persistent data counter mismatch")
            counter(1)
            filt = "label=fusionpanel.compose.stack=" + stack
            volumes = command(["docker", "volume", "ls", "-q", "--filter", filt]).split()
            if len(volumes) != 1:
                raise RuntimeError("Expected one owned named volume")
            if request(base + "/purge", "POST", confirm, key="running-purge-" + RUN)[0] != 409:
                raise RuntimeError("Purge of running stack was not rejected")
            if request(base + "/stop", "POST", key="data-stop-" + RUN)[0] != 202:
                raise RuntimeError("Stateful stop was not queued")
            wait_state("stopped")
            assert_port_closed(port)
            if request(base + "/deploy", "POST", key="data-start-" + RUN)[0] != 202:
                raise RuntimeError("Stateful start was not queued")
            wait_state("running")
            wait_http(port, b"compose-real-ok")
            counter(2)
            if request(base + "/remove", "POST", key="data-remove-" + RUN)[0] != 202:
                raise RuntimeError("Stateful remove was not queued")
            wait_state("removed")
            assert_port_closed(port)
            if command(["docker", "volume", "ls", "-q", "--filter", filt]).split() != volumes:
                raise RuntimeError("Remove did not retain the owned volume")
            if request(base, "DELETE")[0] != 409:
                raise RuntimeError("Definition deletion with retained data was not rejected")
            if request(base + "/deploy", "POST", key="data-redeploy-" + RUN)[0] != 202:
                raise RuntimeError("Stateful redeploy was not queued")
            wait_state("running")
            wait_http(port, b"compose-real-ok")
            counter(3)
            if request(base + "/remove", "POST", key="data-remove2-" + RUN)[0] != 202:
                raise RuntimeError("Second removal was not queued")
            wait_state("removed")
            if request(base + "/purge", "POST", {"confirm_stack_id": str(uuid.uuid4())},
                       key="bad-confirm-" + RUN)[0] != 400:
                raise RuntimeError("Incorrect purge confirmation was not rejected")
            if request(base + "/purge", "POST", confirm, key="other-purge-" + RUN, tenant_id=other)[0] != 404:
                raise RuntimeError("Cross-tenant purge was not rejected")
            if request(base + "/purge", "POST", confirm, key="data-purge-" + RUN)[0] != 202:
                raise RuntimeError("Explicit data purge was not queued")
            wait_state("purged")
            if command(["docker", "volume", "ls", "-q", "--filter", filt]).strip():
                raise RuntimeError("Owned volume remains after purge")
            if request(base, "DELETE")[0] != 204:
                raise RuntimeError("Purged definition deletion failed")
            print("PASS real API, targeted agent, Docker Compose, HTTP, ownership, idempotency, lifecycle and persistent volume")
        finally:
            # Remove only resources bearing this run's exact stack identity.
            if stack:
                filt = "label=fusionpanel.compose.stack=" + stack
                for kind, listing, removal in [
                    ("containers", ["docker", "ps", "-a", "-q", "--filter", filt], ["docker", "rm", "-f"]),
                    ("networks", ["docker", "network", "ls", "-q", "--filter", filt], ["docker", "network", "rm"]),
                    ("volumes", ["docker", "volume", "ls", "-q", "--filter", filt], ["docker", "volume", "rm"]),
                ]:
                    try:
                        items = command(listing).split()
                        if items:
                            command([*removal, *items])
                    except Exception:
                        print("Cleanup failed for owned " + kind)
            for child in reversed(processes):
                if child.poll() is None:
                    os.killpg(child.pid, signal.SIGTERM)
                    try:
                        child.wait(timeout=5)
                    except subprocess.TimeoutExpired:
                        os.killpg(child.pid, signal.SIGKILL)
                        child.wait()
            for image in reversed(owned_images):
                subprocess.run(["docker", "image", "rm", image], stdout=subprocess.DEVNULL,
                               stderr=subprocess.DEVNULL, timeout=30, check=False)
            if registry:
                command(["docker", "rm", "-f", registry])


if __name__ == "__main__":
    main()
