#!/usr/bin/env python3
"""Exercise real API processes and SQLite recovery on isolated loopback."""
import contextlib
import http.client
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import secrets
import socket
import sqlite3
import subprocess
import sys
import tempfile
import threading
import time
import urllib.error
import urllib.request
import uuid


class PartitionProxy(ThreadingHTTPServer):
    daemon_threads = True

    def __init__(self):
        super().__init__(("127.0.0.1", 0), ProxyHandler)
        self.upstream = None
        self.partitioned = threading.Event()


class ProxyHandler(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_GET(self):
        self.forward()

    def do_POST(self):
        self.forward()

    def forward(self):
        if self.server.partitioned.is_set() or self.server.upstream is None:
            self.connection.shutdown(socket.SHUT_RDWR)
            self.connection.close()
            return
        size = int(self.headers.get("Content-Length", "0"))
        if size < 0 or size > 65536:
            self.send_error(413)
            return
        headers = {
            key: self.headers[key]
            for key in ("Authorization", "Content-Type", "Idempotency-Key", "X-FusionPanel-Tenant-ID")
            if key in self.headers
        }
        connection = http.client.HTTPConnection("127.0.0.1", self.server.upstream, timeout=3)
        try:
            connection.request(self.command, self.path, self.rfile.read(size), headers)
            response = connection.getresponse()
            body = response.read(65537)
            if len(body) > 65536:
                raise RuntimeError("proxy response exceeded fixture limit")
            self.send_response(response.status)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)
        except (OSError, http.client.HTTPException):
            self.close_connection = True
        finally:
            connection.close()


def free_port():
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        return sock.getsockname()[1]


def main():
    if len(sys.argv) != 2 or not Path(sys.argv[1]).is_absolute() or not Path(sys.argv[1]).is_file():
        raise SystemExit("BLOCKED: absolute API executable required")
    binary = sys.argv[1]
    admin = secrets.token_hex(32)
    opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
    tenant_a, tenant_b = str(uuid.uuid4()), str(uuid.uuid4())

    def request(port, method, path, tenant=None, body=None, key=None):
        headers = {"Authorization": f"Bearer {admin}", "Content-Type": "application/json"}
        if tenant:
            headers["X-FusionPanel-Tenant-ID"] = tenant
        if key:
            headers["Idempotency-Key"] = key
        data = None if body is None else json.dumps(body).encode()
        req = urllib.request.Request(
            f"http://127.0.0.1:{port}{path}", data=data, headers=headers, method=method,
        )
        try:
            response = opener.open(req, timeout=4)
        except urllib.error.HTTPError as error:
            response = error
        with response:
            data = response.read(65537)
            if len(data) > 65536:
                raise RuntimeError("API response exceeded fixture limit")
            return response.status, json.loads(data) if data else None

    def expect(status, port, method, path, tenant=None, body=None, key=None):
        actual, result = request(port, method, path, tenant, body, key)
        if actual != status:
            raise RuntimeError(f"{method} {path}: expected {status}, got {actual}")
        return result

    def create_site(port, tenant, label):
        domain = f"{label}.example.com"
        result = expect(202, port, "POST", "/v1/websites", tenant, {
            "kind": "static", "domain": domain,
            "document_root": f"/srv/fusionpanel/sites/{domain}/public",
        }, f"s50-dr-{label}")
        return result["site"]["id"], domain

    def check_site(port, tenant, site):
        site_id, domain = site
        data = expect(200, port, "GET", f"/v1/websites/{site_id}", tenant)
        if data["website"]["domain"] != domain or data["website"]["tenant_id"] != tenant:
            raise RuntimeError("restored website identity mismatch")

    with tempfile.TemporaryDirectory(prefix="s50-api-dr-") as directory, contextlib.ExitStack() as stack:
        root = Path(directory)
        live = root / "live.sqlite"
        snapshot = root / "snapshot.sqlite"
        restored = root / "restored.sqlite"

        def start_api(db):
            port = free_port()
            env = {
                "PATH": os.defpath, "HOME": directory,
                "FUSIONPANEL_ADMIN_TOKEN": admin,
                "FUSIONPANEL_LISTEN": f"127.0.0.1:{port}",
                "FUSIONPANEL_DATABASE_URL": str(db),
            }
            process = subprocess.Popen(
                [binary], env=env, stdin=subprocess.DEVNULL,
                stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
            )

            def stop():
                if process.poll() is None:
                    process.kill()
                    process.wait(timeout=5)

            stack.callback(stop)
            for _ in range(150):
                if process.poll() is not None:
                    raise RuntimeError("API exited before readiness")
                try:
                    status, payload = request(port, "GET", "/v1/health")
                    if status == 200 and payload["service"] == "fusionpanel-api" and process.poll() is None:
                        return process, port
                except (OSError, urllib.error.URLError, ValueError):
                    pass
                time.sleep(0.2)
            raise RuntimeError("API readiness timed out")

        primary, primary_port = start_api(live)
        # Tenant bootstrap has no public create-tenant route. Seed only these
        # fixture records; all website writes and reads go through the real API.
        with sqlite3.connect(live, timeout=5) as db:
            for tenant in (tenant_a, tenant_b):
                db.execute(
                    "INSERT INTO resources (resource_id, tenant_id, ownership_mode, revision, desired_state) "
                    "VALUES (?, ?, ?, 1, ?)",
                    (tenant, tenant, json.dumps("PlatformManaged"), json.dumps({"name": "DR fixture"})),
                )
        site_a = create_site(primary_port, tenant_a, "before-a")
        site_b = create_site(primary_port, tenant_b, "before-b")
        check_site(primary_port, tenant_a, site_a)
        expect(404, primary_port, "GET", f"/v1/websites/{site_a[0]}", tenant_b)
        secondary, secondary_port = start_api(live)
        check_site(secondary_port, tenant_b, site_b)

        deadline = time.monotonic() + 30

        def progress(*_):
            if time.monotonic() > deadline:
                raise RuntimeError("SQLite backup timed out")

        with sqlite3.connect(live, timeout=5) as source, sqlite3.connect(snapshot) as destination:
            source.backup(destination, pages=128, progress=progress, sleep=0.05)
        with sqlite3.connect(snapshot) as db:
            if db.execute("PRAGMA integrity_check").fetchone()[0] != "ok":
                raise RuntimeError("snapshot integrity check failed")

        proxy = PartitionProxy()
        thread = threading.Thread(target=proxy.serve_forever, daemon=True)
        thread.start()
        stack.callback(thread.join, 5)
        stack.callback(proxy.server_close)
        stack.callback(proxy.shutdown)
        proxy_port = proxy.server_address[1]
        proxy.upstream = primary_port
        check_site(proxy_port, tenant_a, site_a)
        proxy.partitioned.set()
        try:
            request(proxy_port, "GET", "/v1/health")
        except (OSError, urllib.error.URLError, http.client.HTTPException):
            pass
        else:
            raise RuntimeError("partition did not cut the proxy connection")
        primary.kill()
        primary.wait(timeout=5)
        proxy.upstream = secondary_port
        proxy.partitioned.clear()
        check_site(proxy_port, tenant_a, site_a)
        post_snapshot = create_site(proxy_port, tenant_a, "after-snapshot")
        check_site(proxy_port, tenant_a, post_snapshot)

        # Restore the consistent snapshot into a separate database. Stop both
        # original processes before starting the restored instance.
        secondary.kill()
        secondary.wait(timeout=5)
        deadline = time.monotonic() + 30
        with sqlite3.connect(snapshot) as source, sqlite3.connect(restored) as destination:
            source.backup(destination, pages=128, progress=progress, sleep=0.05)
        restored_process, restored_port = start_api(restored)
        proxy.upstream = restored_port
        check_site(proxy_port, tenant_a, site_a)
        check_site(proxy_port, tenant_b, site_b)
        expect(404, proxy_port, "GET", f"/v1/websites/{site_a[0]}", tenant_b)
        expect(404, proxy_port, "GET", f"/v1/websites/{post_snapshot[0]}", tenant_a)
        with sqlite3.connect(f"{restored.as_uri()}?mode=ro", uri=True) as db:
            if db.execute("PRAGMA integrity_check").fetchone()[0] != "ok":
                raise RuntimeError("restored integrity check failed")
            for tenant in (tenant_a, tenant_b):
                row = db.execute(
                    "SELECT tenant_id FROM resources WHERE resource_id = ?", (tenant,),
                ).fetchone()
                if row != (tenant,):
                    raise RuntimeError("tenant resource missing after restore")
        new_site = create_site(proxy_port, tenant_b, "after-restore")
        check_site(proxy_port, tenant_b, new_site)
        # Read through a fresh process to prove the post-restore write persisted.
        restored_process.kill()
        restored_process.wait(timeout=5)
        _, reopened_port = start_api(restored)
        check_site(reopened_port, tenant_b, new_site)

    print("PASS: real API processes, loopback partition, primary kill, shared SQLite failover, snapshot restore and persisted writes")


if __name__ == "__main__":
    main()
