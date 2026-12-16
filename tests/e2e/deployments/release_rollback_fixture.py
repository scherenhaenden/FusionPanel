#!/usr/bin/env python3
"""Hosted-only, isolated rootless Podman fixture for the actual release driver."""
import http.client
import http.server
import json
import os
import pathlib
import re
import shutil
import signal
import subprocess
import sys
import threading
import time
import uuid

ROOT = pathlib.Path(os.environ["FP_S46_ROOT"])
RUN = f"p46-{os.environ['GITHUB_RUN_ID']}-{os.environ['GITHUB_RUN_ATTEMPT']}"
if (os.environ.get("GITHUB_ACTIONS") != "true"
        or os.environ.get("RUNNER_ENVIRONMENT") != "github-hosted"
        or os.getuid() == 0 or ROOT != pathlib.Path("/tmp") / RUN
        or ROOT.is_symlink() or not ROOT.is_dir() or ROOT.stat().st_uid != os.getuid()
        or ROOT.stat().st_mode & 0o077):
    raise SystemExit("BLOCKED: private hosted-runner scratch required")

def setup_env():
    for part in ("home", "config", "data", "cache", "runtime", "storage", "runroot", "tmp", "bin"):
        (ROOT / part).mkdir(mode=0o700, exist_ok=True)
    (ROOT / "containers.conf").write_text('[engine]\nevents_logger = "file"\n')
    env = os.environ.copy()
    # Preserve the hosted Rust toolchain when isolating the Podman home.
    env.setdefault("RUSTUP_HOME", str(pathlib.Path.home() / ".rustup"))
    env.setdefault("CARGO_HOME", str(pathlib.Path.home() / ".cargo"))
    env.update(HOME=str(ROOT / "home"), XDG_CONFIG_HOME=str(ROOT / "config"),
               XDG_DATA_HOME=str(ROOT / "data"), XDG_CACHE_HOME=str(ROOT / "cache"),
               XDG_RUNTIME_DIR=str(ROOT / "runtime"), TMPDIR=str(ROOT / "tmp"),
               CONTAINERS_CONF=str(ROOT / "containers.conf"), GIT_CONFIG_NOSYSTEM="1",
               GIT_CONFIG_GLOBAL="/dev/null", GIT_TERMINAL_PROMPT="0")
    return env

def run(args, env, timeout=60, **kwargs):
    return subprocess.run(args, env=env, check=True, timeout=timeout, **kwargs)

def podman_args():
    return [shutil.which("podman") or "podman", "--remote=false", "--root", str(ROOT / "storage"),
            "--runroot", str(ROOT / "runroot"), "--storage-driver=vfs",
            "--tmpdir", str(ROOT / "tmp")]

def cleanup(env):
    if (ROOT / "engine-ok").exists():
        info = json.loads(run(podman_args() + ["info", "--format", "json"], env,
                              capture_output=True, text=True).stdout)
        if (info["host"]["security"]["rootless"] is not True
                or pathlib.Path(info["store"]["graphRoot"]).resolve() != ROOT / "storage"):
            raise RuntimeError("cleanup blocked: unexpected engine")
        names = run(podman_args() + ["ps", "--all", "--format", "{{.Names}}"], env,
                    capture_output=True, text=True).stdout.splitlines()
        project_file = ROOT / "project-id"
        project_prefix = None
        if project_file.exists():
            project_prefix = "fp-dep-" + uuid.UUID(project_file.read_text()).hex[:8] + "-r"
        for name in names:
            if not (name.startswith("fp-s46-") or
                    (project_prefix and name.startswith(project_prefix) and name[len(project_prefix):].isdigit())):
                raise RuntimeError("cleanup blocked: unexpected container")
            run(podman_args() + ["rm", "--force", name], env)
        volumes = run(podman_args() + ["volume", "ls", "--format", "{{.Name}}"], env,
                      capture_output=True, text=True).stdout.splitlines()
        for volume in volumes:
            if volume != f"fp-s46-{os.environ['GITHUB_RUN_ID']}-existing":
                raise RuntimeError("cleanup blocked: unexpected volume")
            run(podman_args() + ["volume", "rm", volume], env)
        tags = run(podman_args() + ["image", "ls", "--format", "{{.Repository}}:{{.Tag}}"],
                   env, capture_output=True, text=True).stdout.splitlines()
        for tag in tags:
            if not tag.startswith("localhost/fp-s46-"):
                raise RuntimeError("cleanup blocked: unexpected image")
            run(podman_args() + ["rmi", "--force", tag], env)
    # A rootless pause process may outlive the command. Verify ownership and
    # start time before stopping only a process recorded inside this scratch.
    for pidfile in ROOT.rglob("pause.pid"):
        try:
            pid = int(pidfile.read_text().strip())
            proc = pathlib.Path("/proc") / str(pid)
            if not proc.exists():
                continue
            if proc.stat().st_uid != os.getuid():
                raise RuntimeError("pause owner mismatch")
            executable = pathlib.Path((proc / "cmdline").read_bytes().split(b"\0")[0].decode()).name
            if executable not in ("catatonit", "podman"):
                raise RuntimeError("unexpected pause executable")
            boot = next(int(s.split()[1]) for s in pathlib.Path("/proc/stat").read_text().splitlines()
                        if s.startswith("btime "))
            ticks = int((proc / "stat").read_text().rsplit(")", 1)[1].split()[19])
            if boot + ticks / os.sysconf("SC_CLK_TCK") < (ROOT / ".created").stat().st_mtime - 5:
                raise RuntimeError("pause predates scratch")
            os.kill(pid, signal.SIGTERM)
            for _ in range(30):
                if not proc.exists():
                    break
                time.sleep(0.1)
            if proc.exists():
                raise RuntimeError("pause cleanup unconfirmed")
        except FileNotFoundError:
            pass
    print("Owned Podman resources cleaned")

def main():
    env = setup_env()
    if sys.argv[1:] == ["--cleanup"]:
        cleanup(env)
        return
    info = json.loads(run(podman_args() + ["info", "--format", "json"], env,
                          capture_output=True, text=True).stdout)
    if (info["host"]["security"]["rootless"] is not True
            or pathlib.Path(info["store"]["graphRoot"]).resolve() != ROOT / "storage"):
        raise SystemExit("BLOCKED: Podman is not isolated and rootless")
    (ROOT / "engine-ok").touch()
    run(podman_args() + ["version"], env)
    source = ROOT / "git"
    source.mkdir()
    (source / "service.c").write_text(r"""
#include <arpa/inet.h>
#include <netinet/in.h>
#include <signal.h>
#include <sys/socket.h>
#include <string.h>
#include <unistd.h>
#include "revision.h"
int main(void) {
    signal(SIGPIPE, SIG_IGN);
    int s = socket(AF_INET, SOCK_STREAM, 0), one = 1;
    struct sockaddr_in a = {0};
    a.sin_family = AF_INET; a.sin_addr.s_addr = htonl(INADDR_ANY); a.sin_port = htons(8080);
    setsockopt(s, SOL_SOCKET, SO_REUSEADDR, &one, sizeof(one));
    if (s < 0 || bind(s, (struct sockaddr *)&a, sizeof(a)) || listen(s, 16)) return 1;
    for (;;) {
        int c = accept(s, 0, 0);
        if (c < 0) continue;
        char request[1024] = {0};
        (void)read(c, request, sizeof(request)-1);
        const char *response = BAD && !strncmp(request, "GET /health ", 12)
            ? "HTTP/1.0 503 Unavailable\r\nContent-Length: 3\r\n\r\nbad"
            : RESPONSE;
        (void)write(c, response, strlen(response)); close(c);
    }
}
""")
    (source / "Containerfile").write_text('FROM scratch\nCOPY service /service\nENTRYPOINT ["/service"]\n')
    run(["git", "init", "-q", str(source)], env)
    images, refs, revisions = {}, {}, {}
    labels = ("a", "volume") if "--volume-guard" in sys.argv[1:] else ("a", "b", "bad")
    for label in labels:
        (source / "Containerfile").write_text(
            'FROM scratch\nCOPY service /service\n'
            + ('VOLUME ["/data"]\n' if label == "volume" else '')
            + 'ENTRYPOINT ["/service"]\n')
        body = f"release-{label}"
        response = f"HTTP/1.0 200 OK\\r\\nContent-Length: {len(body)}\\r\\n\\r\\n{body}"
        (source / "revision.h").write_text(f'#define BAD {int(label == "bad")}\n#define RESPONSE "{response}"\n')
        run(["git", "-C", str(source), "add", "."], env)
        run(["git", "-C", str(source), "-c", "user.name=Fixture", "-c",
             "user.email=fixture@example.invalid", "commit", "-qm", label], env)
        revision = run(["git", "-C", str(source), "rev-parse", "HEAD"], env,
                       capture_output=True, text=True).stdout.strip()
        revisions[label] = revision
        context = ROOT / ("context-" + label)
        context.mkdir()
        for filename in ("service.c", "revision.h", "Containerfile"):
            data = run(["git", "-C", str(source), "show", f"{revision}:{filename}"], env,
                       capture_output=True).stdout
            (context / filename).write_bytes(data)
        run(["cc", "-static", "-Os", "-s", "-o", str(context / "service"),
             str(context / "service.c")], env)
        (context / "service").chmod(0o755)
        tag = f"localhost/fp-s46-{os.environ['GITHUB_RUN_ID']}-{label}:fixture"
        run(podman_args() + ["build", "--network", "none", "--pull=never", "--memory",
                             "256m", "--cpu-quota", "100000", "--tag", tag, str(context)], env)
        image_id = run(podman_args() + ["image", "inspect", "--format", "{{.Id}}", tag],
                       env, capture_output=True, text=True).stdout.strip().removeprefix("sha256:")
        if not re.fullmatch(r"[0-9a-f]{64}", image_id):
            raise RuntimeError("invalid image ID")
        # Export the real OCI manifest and verify its config points to the built
        # image. The adapter resolves this pinned manifest to the local image ID.
        oci = ROOT / ("oci-" + label)
        run(podman_args() + ["save", "--format", "oci-dir", "--output", str(oci), tag], env)
        import hashlib
        index = json.loads((oci / "index.json").read_text())
        manifests = index["manifests"]
        if len(manifests) != 1:
            raise RuntimeError("ambiguous OCI manifest")
        digest = manifests[0]["digest"]
        if not re.fullmatch(r"sha256:[0-9a-f]{64}", digest):
            raise RuntimeError("invalid OCI digest")
        blob = (oci / "blobs" / "sha256" / digest.split(":")[1]).read_bytes()
        if hashlib.sha256(blob).hexdigest() != digest.split(":")[1]:
            raise RuntimeError("OCI manifest hash mismatch")
        if json.loads(blob)["config"]["digest"] != "sha256:" + image_id:
            raise RuntimeError("OCI config does not match built image")
        ref = f"localhost/fp-s46-{label}@{digest}"
        images[label], refs[ref] = ref, image_id
        print(f"Built {label}: git={revision} manifest={digest}", flush=True)
    if "--volume-guard" in sys.argv[1:]:
        volume = f"fp-s46-{os.environ['GITHUB_RUN_ID']}-existing"
        run(podman_args() + ["volume", "create", volume], env)
        mount = run(podman_args() + ["volume", "inspect", "--format", "{{.Mountpoint}}", volume],
                    env, capture_output=True, text=True).stdout.strip()
        mount = pathlib.Path(mount).resolve()
        if not mount.is_relative_to(ROOT / "storage") or not mount.is_dir():
            raise RuntimeError("unexpected fixture volume location")
        (mount / "sentinel").write_text("preserve-existing-data")
        (ROOT / "volume-path").write_text(str(mount))
    (ROOT / "images.json").write_text(json.dumps(images))
    (ROOT / "revisions.json").write_text(json.dumps(revisions))
    (ROOT / "refs.json").write_text(json.dumps(refs))
    (ROOT / "docker-prefix.json").write_text(json.dumps(podman_args()))
    wrapper = ROOT / "bin" / "docker"
    shutil.copyfile(pathlib.Path(__file__).with_name("release_rollback_docker.py"), wrapper)
    wrapper.chmod(0o700)
    env.update(PATH=str(ROOT / "bin") + os.pathsep + env["PATH"],
               FUSIONPANEL_DEPLOY_STATE_DIR=str(ROOT / "state"),
               FUSIONPANEL_DEPLOY_ROUTES_DIR=str(ROOT / "routes"))
    env.pop("FUSIONPANEL_DEPLOY_RELOAD_CMD", None)
    routes = ROOT / "routes"
    class Proxy(http.server.BaseHTTPRequestHandler):
        def log_message(self, *_):
            pass
        def do_GET(self):
            try:
                route = (routes / "release.example.test.upstream").read_text()
                match = re.fullmatch(r"server 127\.0\.0\.1:(\d+);\n", route)
                if not match:
                    raise ValueError("invalid upstream")
                conn = http.client.HTTPConnection("127.0.0.1", int(match.group(1)), timeout=2)
                try:
                    conn.request("GET", "/")
                    response = conn.getresponse()
                    body = response.read(4097)
                    if len(body) > 4096:
                        raise ValueError("oversized upstream response")
                    self.send_response(response.status)
                    self.send_header("Content-Length", str(len(body)))
                    self.end_headers()
                    self.wfile.write(body)
                finally:
                    conn.close()
            except (OSError, ValueError, http.client.HTTPException):
                self.send_error(502)
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Proxy)
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    env["FP_S46_PROXY_URL"] = f"http://127.0.0.1:{server.server_port}/"
    try:
        if "--volume-guard" in sys.argv[1:]:
            run(["cargo", "test", "--locked", "--manifest-path", "crates/agent/Cargo.toml",
                 "--test", "release_rollback_live", "--", "--ignored", "--exact",
                 "hosted_volume_guard", "--nocapture"], env, timeout=480)
            mount = pathlib.Path((ROOT / "volume-path").read_text())
            if not mount.resolve().is_relative_to(ROOT / "storage"):
                raise RuntimeError("fixture volume location changed")
            if (mount / "sentinel").read_text() != "preserve-existing-data":
                raise RuntimeError("existing volume changed")
        elif "--api" in sys.argv[1:]:
            run(["cargo", "test", "--locked", "-p", "fusionpanel-api", "--bin", "fusionpanel-api",
                 "cicd_ext::release_tests::hosted_attested_release", "--", "--ignored", "--exact",
                 "--nocapture"], env, timeout=480)
        else:
            run(["cargo", "test", "--locked", "--manifest-path", "crates/agent/Cargo.toml",
                 "--test", "release_rollback_live", "--", "--ignored", "--exact",
                 "hosted_release_rollback", "--nocapture"], env, timeout=480)
        names = run(podman_args() + ["ps", "--format", "{{.Names}}"], env,
                    capture_output=True, text=True).stdout.splitlines()
        project_file = ROOT / "project-id"
        if "--api" in sys.argv[1:]:
            expected = "fp-dep-" + uuid.UUID(project_file.read_text()).hex[:8] + "-r1"
            if names != [expected]:
                raise RuntimeError("expected only the restored project revision to be running")
        elif len(names) != 1 or not names[0].startswith("fp-s46-"):
            raise RuntimeError("expected exactly one running release")
        print("PASS: real rootless container, HTTP proxy and release rollback", flush=True)
    except subprocess.CalledProcessError:
        diagnostics = ROOT / "container-diagnostics.log"
        if diagnostics.exists():
            print(diagnostics.read_text()[-8000:], file=sys.stderr, flush=True)
        raise
    finally:
        server.shutdown()
        server.server_close()
        thread.join(timeout=5)

if __name__ == "__main__":
    main()
