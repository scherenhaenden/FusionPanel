#!/usr/bin/env python3
"""Exercise the OCI catalog reader against a disposable Distribution registry.

Runs only on hosted CI. A loopback TLS proxy lets the test exercise TLS and
real registry responses without changing the production public-host policy.
"""
import hashlib
import http.client
import http.server
import json
import os
from pathlib import Path
import ssl
import subprocess
import tempfile
import threading
import time
import urllib.parse

if (os.environ.get("GITHUB_ACTIONS"), os.environ.get("RUNNER_ENVIRONMENT")) != ("true", "github-hosted"):
    raise SystemExit("Hosted runner required")
port = int(os.environ["FP_S49_OCI_REGISTRY_PORT"])
if not 1024 <= port <= 65535:
    raise SystemExit("Invalid loopback registry port")


def request(method, path, body=None, headers=None):
    if not path.startswith("/v2/"):
        raise ValueError("Invalid registry path")
    conn = http.client.HTTPConnection("127.0.0.1", port, timeout=15)
    try:
        conn.request(method, path, body=body, headers=headers or {})
        response = conn.getresponse()
        data = response.read(2_097_153)
        if len(data) > 2_097_152:
            raise RuntimeError("Registry response exceeds limit")
        return response.status, dict(response.getheaders()), data
    finally:
        conn.close()


def require(status, expected):
    if status != expected:
        raise RuntimeError(f"Registry returned {status}, expected {expected}")


for _ in range(60):
    try:
        require(request("GET", "/v2/")[0], 200)
        break
    except (OSError, RuntimeError):
        time.sleep(1)
else:
    raise RuntimeError("Registry did not start")

repo = "/v2/fusionpanel/catalog"


def digest(data):
    return hashlib.sha256(data).hexdigest()


def blob(data):
    sha = digest(data)
    status, headers, _ = request("POST", repo + "/blobs/uploads/", b"")
    require(status, 202)
    location = urllib.parse.urlsplit(headers["Location"])
    query = location.query + ("&" if location.query else "") + urllib.parse.urlencode({"digest": "sha256:" + sha})
    status, _, _ = request("PUT", location.path + "?" + query, data,
                           {"Content-Type": "application/octet-stream"})
    require(status, 201)
    return sha


def manifest(tag, media_type, catalog, config):
    obj = {"schemaVersion": 2, "mediaType": "application/vnd.oci.image.manifest.v1+json",
           "config": {"mediaType": "application/vnd.oci.image.config.v1+json",
                      "digest": "sha256:" + digest(config), "size": len(config)},
           "layers": [{"mediaType": media_type, "digest": "sha256:" + digest(catalog),
                       "size": len(catalog)}]}
    data = json.dumps(obj, separators=(",", ":")).encode()
    status, _, _ = request("PUT", repo + "/manifests/" + tag, data,
                           {"Content-Type": obj["mediaType"]})
    require(status, 201)
    return digest(data)


class Proxy(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        try:
            status, headers, data = request("GET", self.path, headers={
                "Accept": self.headers.get("Accept", "application/json")})
            self.send_response(status)
            self.send_header("Content-Type", headers.get("Content-Type", "application/octet-stream"))
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)
        except (OSError, ValueError, RuntimeError):
            self.send_error(502)

    def log_message(self, *_):
        pass


catalog = b'[{"id":"fixture-app","name":"Fixture","version":"1","description":"OCI fixture"}]'
config = b'{"architecture":"amd64","os":"linux","rootfs":{"type":"layers","diff_ids":[]}}'
blob(config)
blob(catalog)
valid = manifest("valid", "application/vnd.fusionpanel.catalog.v1+json", catalog, config)
wrong = manifest("wrong", "application/octet-stream", catalog, config)

with tempfile.TemporaryDirectory(prefix="fp-s49-oci-") as directory:
    root = Path(directory)
    cert, key = root / "cert.pem", root / "key.pem"
    ca, ca_key, csr = root / "ca.pem", root / "ca-key.pem", root / "request.pem"
    extensions = root / "extensions.cnf"
    extensions.write_text("basicConstraints=critical,CA:FALSE\n"
                          "keyUsage=critical,digitalSignature,keyEncipherment\n"
                          "extendedKeyUsage=serverAuth\nsubjectAltName=IP:127.0.0.1\n")

    def openssl(*args):
        subprocess.run(["openssl", *map(str, args)], check=True,
                       stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)

    openssl("req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "1",
            "-subj", "/CN=Fixture CA", "-addext", "basicConstraints=critical,CA:TRUE",
            "-keyout", ca_key, "-out", ca)
    openssl("req", "-newkey", "rsa:2048", "-nodes", "-subj", "/CN=localhost",
            "-keyout", key, "-out", csr)
    openssl("x509", "-req", "-in", csr, "-CA", ca, "-CAkey", ca_key,
            "-CAcreateserial", "-days", "1", "-extfile", extensions, "-out", cert)
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Proxy)
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    context.load_cert_chain(cert, key)
    server.socket = context.wrap_socket(server.socket, server_side=True)
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    try:
        env = dict(os.environ, FP_S49_OCI_TLS_ORIGIN=f"https://127.0.0.1:{server.server_port}",
                   FP_S49_OCI_CA=str(ca), FP_S49_OCI_VALID=valid, FP_S49_OCI_WRONG_TYPE=wrong)
        subprocess.run(["cargo", "test", "--locked", "-p", "fusionpanel-plugin-runtime", "--lib",
                        "loopback_tests::hosted_oci_registry_catalog", "--", "--ignored", "--exact",
                        "--test-threads=1"], env=env, check=True, timeout=180)
    finally:
        server.shutdown()
        server.server_close()
        thread.join(timeout=5)
print("Real OCI Distribution manifest and layer sync verified over loopback TLS")
