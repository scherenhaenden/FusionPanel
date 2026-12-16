#!/usr/bin/env python3
"""Exercise two API processes against a real PostgreSQL service through TLS.

The loopback proxy terminates PostgreSQL's SSLRequest handshake. The hosted
service is reachable only from the disposable CI runner.
"""
import json
import os
from pathlib import Path
import socket
import socketserver
import sqlite3
import ssl
import struct
import subprocess
import sys
import tempfile
import threading
import time
import urllib.error
import urllib.request
import uuid


def free_port():
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        return sock.getsockname()[1]


def main():
    binaries = Path(sys.argv[1]).resolve()
    upstream = int(os.environ["FP_S46_SERVICE_PORT"])
    with tempfile.TemporaryDirectory(prefix="fp-s46-api-") as tmp:
        root = Path(tmp)
        def openssl(*args):
            subprocess.run(["openssl", *args], check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        openssl("req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "1",
                "-subj", "/CN=FP S46 CA", "-keyout", str(root/"ca.key"), "-out", str(root/"ca.pem"),
                "-addext", "basicConstraints=critical,CA:TRUE")
        openssl("req", "-new", "-newkey", "rsa:2048", "-nodes", "-subj", "/CN=localhost",
                "-keyout", str(root/"server.key"), "-out", str(root/"server.csr"))
        (root/"extensions").write_text("subjectAltName=DNS:localhost\nextendedKeyUsage=serverAuth\n")
        openssl("x509", "-req", "-in", str(root/"server.csr"), "-CA", str(root/"ca.pem"),
                "-CAkey", str(root/"ca.key"), "-CAcreateserial", "-days", "1",
                "-extfile", str(root/"extensions"), "-out", str(root/"server.pem"))
        openssl("x509", "-in", str(root/"ca.pem"), "-outform", "DER", "-out", str(root/"ca.der"))
        tls = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        tls.load_cert_chain(root/"server.pem", root/"server.key")

        class Proxy(socketserver.BaseRequestHandler):
            def handle(self):
                client = self.request
                client.settimeout(10)
                request = b""
                while len(request) < 8:
                    chunk = client.recv(8 - len(request))
                    if not chunk:
                        return
                    request += chunk
                if request != struct.pack("!II", 8, 80877103):
                    return
                client.sendall(b"S")
                with tls.wrap_socket(client, server_side=True) as secure:
                    with socket.create_connection(("127.0.0.1", upstream), timeout=10) as server:
                        secure.settimeout(None)
                        server.settimeout(None)
                        def copy(src, dst):
                            try:
                                while data := src.recv(65536):
                                    dst.sendall(data)
                            except OSError:
                                pass
                            finally:
                                try:
                                    dst.shutdown(socket.SHUT_WR)
                                except OSError:
                                    pass
                        thread = threading.Thread(target=copy, args=(secure, server), daemon=True)
                        thread.start()
                        copy(server, secure)
                        thread.join(timeout=2)

        class Server(socketserver.ThreadingTCPServer):
            allow_reuse_address = True
            daemon_threads = True

        proxy = Server(("127.0.0.1", 0), Proxy)
        thread = threading.Thread(target=proxy.serve_forever, daemon=True)
        thread.start()
        processes = []
        logs = []
        db = root/"panel.sqlite"
        tenant, other = str(uuid.uuid4()), str(uuid.uuid4())
        token = "fixture-only-admin"
        dsn = (f"host=localhost port={proxy.server_address[1]} user=fp "
               f"password={os.environ['FP_S46_SERVICE_PASSWORD']} dbname=fp")
        base_env = dict(os.environ, FUSIONPANEL_ADMIN_TOKEN=token,
                        FUSIONPANEL_DATABASE_URL=str(db))
        for key in ("FUSIONPANEL_POSTGRES_DSN", "FUSIONPANEL_POSTGRES_SOURCE_ID", "FUSIONPANEL_POSTGRES_CA_DER"):
            base_env.pop(key, None)

        def stop(proc):
            if proc.poll() is None:
                proc.terminate()
                try:
                    proc.wait(timeout=10)
                except subprocess.TimeoutExpired:
                    proc.kill()
                    proc.wait()

        def request(port, path, body=None, tenant_id=tenant):
            req = urllib.request.Request(f"http://127.0.0.1:{port}{path}",
                data=None if body is None else json.dumps(body).encode(),
                method="GET" if body is None else ("PUT" if "expected_revision" in body else "POST"),
                headers={"Authorization": "Bearer " + token, "X-FusionPanel-Tenant-ID": tenant_id,
                         "Content-Type": "application/json"})
            try:
                with urllib.request.urlopen(req, timeout=10) as response:
                    return response.status, json.load(response)
            except urllib.error.HTTPError as error:
                return error.code, error.read().decode()

        def start(env):
            port = free_port()
            log = (root/f"api-{port}.log").open("w+")
            logs.append(log)
            proc = subprocess.Popen([str(binaries/"fusionpanel-api")],
                env=dict(env, FUSIONPANEL_LISTEN=f"127.0.0.1:{port}"), stdout=log, stderr=log)
            processes.append(proc)
            for _ in range(160):
                if proc.poll() is not None:
                    log.seek(0)
                    raise RuntimeError("API exited: " + log.read())
                try:
                    if request(port, "/v1/health")[0] == 200:
                        return proc, port
                except OSError:
                    pass
                time.sleep(0.25)
            raise RuntimeError("API startup timed out")

        try:
            bootstrap, _ = start(base_env)
            with sqlite3.connect(db, timeout=10) as conn:
                for t in (tenant, other):
                    conn.execute("INSERT INTO resources VALUES(?,?,?,1,?,NULL)",
                                 (str(uuid.uuid4()), t, '"PlatformManaged"', '{}'))
            stop(bootstrap)
            cli_env = dict(base_env, FUSIONPANEL_POSTGRES_DSN=dsn)
            command = [str(binaries/"fusionpanel-control-replica"), "--sqlite", str(db),
                       "--ca-der", str(root/"ca.der")]
            result = subprocess.check_output([*command, "snapshot"], env=cli_env, text=True)
            source = next(part.split("=", 1)[1] for part in result.split() if part.startswith("source="))
            subprocess.run([*command, "activate-resources", "--confirm-resource-only-cutover"],
                           env=cli_env, check=True)
            pg_env = dict(base_env, FUSIONPANEL_POSTGRES_DSN=dsn,
                          FUSIONPANEL_POSTGRES_SOURCE_ID=source,
                          FUSIONPANEL_POSTGRES_CA_DER=str(root/"ca.der"))
            def wait_leader(port, previous=None):
                deadline = time.monotonic() + 25
                while time.monotonic() < deadline:
                    status, health = request(port, "/v1/control/leader")
                    if status == 200 and health and (previous is None or
                            health["fencing_token"] > previous["fencing_token"]):
                        return health
                    time.sleep(0.5)
                raise AssertionError("leader election timed out")

            primary, first = start(pg_env)
            old_leader = wait_leader(first)
            _, second = start(pg_env)
            assert wait_leader(second)["owner"] == old_leader["owner"]
            resource = str(uuid.uuid4())
            body = {"id": resource, "ownership_mode": "PlatformManaged", "desired_state": {"value": 1}}
            assert request(first, "/v1/control/resources", body)[0] == 200
            path = "/v1/control/resources/" + resource
            assert request(second, path)[1]["desired_state"]["value"] == 1
            assert request(second, path, tenant_id=other)[0] == 404
            status, update = request(second, path, {"expected_revision": 1, "desired_state": {"value": 2}})
            assert status == 200 and update["revision"] == 2
            assert request(first, path, {"expected_revision": 1, "desired_state": {"value": 3}})[0] == 409
            stop(primary)
            new_leader = wait_leader(second, old_leader)
            assert new_leader["owner"] != old_leader["owner"]
            assert new_leader["resource_count"] >= 3
            assert request(second, path)[1]["revision"] == 2
            status, update = request(second, path, {"expected_revision": 2, "desired_state": {"value": 4}})
            assert status == 200 and update["revision"] == 3
            _, restarted = start(pg_env)
            assert request(restarted, path)[1]["desired_state"]["value"] == 4
            with sqlite3.connect(db) as conn:
                assert conn.execute("SELECT COUNT(*) FROM resources WHERE resource_id=?", (resource,)).fetchone()[0] == 0
            print("PASS real PostgreSQL resource cutover, two API replicas, tenant isolation, CAS, restart and fenced leader promotion")
        finally:
            for proc in processes:
                stop(proc)
            for log in logs:
                log.close()
            proxy.shutdown()
            proxy.server_close()
            thread.join(timeout=2)


if __name__ == "__main__":
    main()
