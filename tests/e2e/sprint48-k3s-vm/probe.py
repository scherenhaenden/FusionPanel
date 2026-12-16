#!/usr/bin/env python3
"""Qualify the real API against a single-node K3s guest. Guest-only."""
import hashlib
import io
import json
import os
from pathlib import Path
import secrets
import socket
import subprocess
import tarfile
import time
import urllib.error
import urllib.request
import uuid

assert Path("/run/fp-s48-vm-fixture").is_file() and os.getuid() == 0
assert Path("/sys/class/dmi/id/sys_vendor").read_text().strip() == "QEMU"
root = Path("/etc/fp-s48")
env = dict(os.environ, KUBECONFIG="/etc/rancher/k3s/k3s.yaml")
opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
api_process = None
stage = "cluster readiness"


def command(args, timeout=60):
    result = subprocess.run(args, env=env, stdin=subprocess.DEVNULL,
                            stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=timeout)
    if result.returncode:
        # Never print kubeconfig, tokens, or arbitrary command output.
        raise RuntimeError(f"{Path(args[0]).name} failed ({result.returncode})")
    return result.stdout


def kubectl(*args):
    return command(["/usr/bin/kubectl", "--request-timeout=15s", *args])


def wait_for(predicate, seconds, description):
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        try:
            if predicate():
                return
        except (RuntimeError, subprocess.TimeoutExpired, FileNotFoundError,
                urllib.error.URLError, ConnectionError, TimeoutError):
            pass
        time.sleep(3)
    raise RuntimeError(f"{description} timed out")


def encoded(obj):
    return json.dumps(obj, separators=(",", ":"), sort_keys=True).encode()


def digest(data):
    return "sha256:" + hashlib.sha256(data).hexdigest()


def image_archive():
    # A self-contained, non-root, read-only workload with an observable log.
    layer = io.BytesIO()
    with tarfile.open(fileobj=layer, mode="w") as archive:
        directory = tarfile.TarInfo("bin")
        directory.type, directory.mode = tarfile.DIRTYPE, 0o755
        archive.addfile(directory)
        binary = Path("/mnt/fp-s48/busybox").read_bytes()
        entry = tarfile.TarInfo("bin/busybox")
        entry.mode, entry.size = 0o755, len(binary)
        archive.addfile(entry, io.BytesIO(binary))
        link = tarfile.TarInfo("bin/sh")
        link.type, link.linkname = tarfile.SYMTYPE, "busybox"
        archive.addfile(link)
    layer = layer.getvalue()
    config = encoded({"architecture": "amd64", "os": "linux", "config": {
        "User": "65534:65534", "Entrypoint": ["/bin/sh", "-c",
        "echo FP_S48_POD_READY; while true; do /bin/busybox sleep 2; done"]},
        "rootfs": {"type": "layers", "diff_ids": [digest(layer)]}})
    def descriptor(media, data):
        return {"mediaType": media, "digest": digest(data), "size": len(data)}
    manifest = encoded({"schemaVersion": 2, "mediaType": "application/vnd.oci.image.manifest.v1+json",
        "config": descriptor("application/vnd.oci.image.config.v1+json", config),
        "layers": [descriptor("application/vnd.oci.image.layer.v1.tar", layer)]})
    manifest_desc = descriptor("application/vnd.oci.image.manifest.v1+json", manifest)
    manifest_desc["annotations"] = {"org.opencontainers.image.ref.name": "docker.io/fpfixture/s48:local"}
    index = encoded({"schemaVersion": 2, "manifests": [manifest_desc]})
    with tarfile.open(root / "workload.tar", "w") as archive:
        for name, data in [("oci-layout", encoded({"imageLayoutVersion": "1.0.0"})),
                           ("index.json", index)] + [
                ("blobs/sha256/" + digest(data).split(":")[1], data)
                for data in (layer, config, manifest)]:
            entry = tarfile.TarInfo(name)
            entry.size, entry.mode = len(data), 0o600
            archive.addfile(entry, io.BytesIO(data))
    command(["/usr/local/bin/k3s", "ctr", "-n", "k8s.io", "images", "import",
             "--digests", str(root / "workload.tar")], timeout=180)
    image = "docker.io/fpfixture/s48@" + digest(manifest)
    command(["/usr/local/bin/k3s", "ctr", "-n", "k8s.io", "images", "tag",
             "docker.io/fpfixture/s48:local", image], timeout=90)
    return image


def api(method, path, body=None, expected=200, tenant=None, extra=None):
    headers = {"Authorization": "Bearer " + admin, "Content-Type": "application/json",
               "X-FusionPanel-Tenant-Id": tenant or tenant_id}
    headers.update(extra or {})
    req = urllib.request.Request(base + path, method=method, headers=headers,
                                 data=encoded(body) if body is not None else None)
    try:
        response = opener.open(req, timeout=90)
    except urllib.error.HTTPError as error:
        raise RuntimeError(f"{method} {path}: HTTP {error.code}") from None
    with response:
        if response.status != expected:
            raise RuntimeError(f"{method} {path}: HTTP {response.status}")
        return json.load(response)


def main():
    global stage, api_process, admin, tenant_id, base
    def node_ready():
        pid = int(os.environ["FP_S48_SERVER_PID"])
        os.kill(pid, 0)
        data = json.loads(kubectl("get", "nodes", "-o", "json"))
        return any(c["type"] == "Ready" and c["status"] == "True"
                   for node in data["items"] for c in node["status"].get("conditions", []))
    wait_for(node_ready, 1200, "K3s node readiness")
    print("FP_S48_K3S_NODE_READY", flush=True)
    stage = "offline workload import"
    image = image_archive()
    kubectl("create", "namespace", "tenant-s48")
    stage = "product bootstrap"
    bootstrap = json.loads(command(["/mnt/fp-s48/fusionpanel-cli", "--json", "bootstrap",
                                    "operator", "--database-url", str(root / "panel.sqlite"),
                                    "--username", "s48-admin"], timeout=120))
    tenant_id = bootstrap["tenant_id"]
    admin = secrets.token_hex(32)
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    base = f"http://127.0.0.1:{port}"
    api_env = {"PATH": "/usr/bin:/bin", "HOME": "/root", "TMPDIR": "/tmp",
               "FUSIONPANEL_ADMIN_TOKEN": admin, "FUSIONPANEL_DATABASE_URL": str(root / "panel.sqlite"),
               "FUSIONPANEL_LISTEN": f"127.0.0.1:{port}",
               "FUSIONPANEL_K8S_INVENTORY": str(root / "inventory.json")}
    cluster = str(uuid.uuid4())
    inventory = [{"cluster_id": cluster, "tenant_id": tenant_id, "name": "fixture",
                  "kubeconfig": "/etc/rancher/k3s/k3s.yaml", "context": "default",
                  "namespace": "tenant-s48", "ingress_class": "nginx",
                  "cluster_issuer": None, "allowed_images": [image]}]
    (root / "inventory.json").write_bytes(encoded(inventory))
    os.chmod(root / "inventory.json", 0o600)
    with (root / "api.log").open("wb") as log:
        api_process = subprocess.Popen(["/mnt/fp-s48/fusionpanel-api"], env=api_env,
                                       stdin=subprocess.DEVNULL, stdout=log, stderr=log)
    def healthy():
        if api_process.poll() is not None:
            raise ValueError("FusionPanel API exited")
        with opener.open(base + "/v1/health", timeout=5) as response:
            return response.status == 200
    wait_for(healthy, 120, "FusionPanel readiness")
    site = api("POST", "/v1/websites", {"kind": "static", "domain": "s48.example.test",
               "document_root": "/srv/fusionpanel/sites/s48.example.test"}, expected=202,
               extra={"Idempotency-Key": str(uuid.uuid4())})["site"]["id"]
    endpoint = f"/v1/kubernetes/clusters/{cluster}/sites/{site}"
    stage = "deployment"
    api("PUT", endpoint, {"image": image, "port": 8080, "replicas": 0, "tls": False})
    status = api("GET", endpoint)
    assert len(status["objects"]) == 3, "missing Kubernetes resources"
    stage = "scale and live logs"
    api("POST", endpoint + "/scale", {"replicas": 2})
    def two_ready():
        status = api("GET", endpoint)
        deployment = next((o for o in status["objects"] if o["kind"] == "deployment"), None)
        return bool(deployment and deployment["spec"]["replicas"] == 2
                    and (deployment.get("status") or {}).get("readyReplicas", 0) == 2)
    wait_for(two_ready, 600, "two ready workload replicas")
    logs = api("GET", endpoint + "/logs")["logs"]
    assert "FP_S48_POD_READY" in logs, "live workload log marker missing"
    print("FP_S48_K3S_DEPLOY_SCALE_LOGS_PASS", flush=True)
    stage = "deletion"
    api("POST", endpoint + "/scale", {"replicas": 0})
    def scaled_down():
        pods = json.loads(kubectl("-n", "tenant-s48", "get", "pods", "-o", "json"))
        return not pods["items"]
    wait_for(scaled_down, 180, "workload scale down")
    api("DELETE", endpoint)
    def removed():
        return not api("GET", endpoint)["objects"]
    wait_for(removed, 180, "resource deletion")
    def pods_removed():
        pods = json.loads(kubectl("-n", "tenant-s48", "get", "pods", "-o", "json"))
        return not pods["items"]
    wait_for(pods_removed, 180, "workload pod deletion")
    print("FP_S48_K3S_DELETE_PASS", flush=True)


try:
    main()
except BaseException as error:
    print(f"FP_S48_K3S_PROBE_FAILED stage={stage} type={type(error).__name__}", flush=True)
    raise
finally:
    if api_process is not None:
        api_process.terminate()
        try:
            api_process.wait(timeout=10)
        except subprocess.TimeoutExpired:
            api_process.kill()
            api_process.wait(timeout=10)
