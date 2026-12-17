#!/usr/bin/env python3
"""Real bound DNS writes and BIND rollback on a hosted runner."""
import json
import os
from pathlib import Path
import signal
import base64
import secrets
import shlex
import socket
import sqlite3
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.request
import uuid


def free_port():
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        return sock.getsockname()[1]


def main():
    assert os.environ.get("GITHUB_ACTIONS") == "true"
    assert os.environ.get("RUNNER_ENVIRONMENT") == "github-hosted"
    api, agent = (str(Path(p).resolve()) for p in sys.argv[1:3])
    bind_root = Path(os.environ["FP_BIND_ROOT"])
    tenant, foreign, zone, admin = (str(uuid.uuid4()) for _ in range(4))
    with tempfile.TemporaryDirectory(prefix="s50-bound-") as directory:
        root = Path(directory)
        api_port, dns_port = free_port(), free_port()
        base = f"http://127.0.0.1:{api_port}"
        db = root / "panel.sqlite"
        env = dict(os.environ, FUSIONPANEL_ADMIN_TOKEN=admin,
                   FUSIONPANEL_LISTEN=f"127.0.0.1:{api_port}",
                   FUSIONPANEL_DATABASE_URL=str(db), FUSIONPANEL_COOKIE_SECURE="false")
        processes = []
        with (root / "services.log").open("w+") as logs:
            def spawn(args, child_env):
                p = subprocess.Popen(args, env=child_env, stdout=logs, stderr=logs)
                processes.append(p)
                return p

            def request(method, path, body=None, key=None, who=tenant, credential=admin):
                headers = {"Authorization": "Bearer " + credential,
                           "X-FusionPanel-Tenant-ID": who, "Content-Type": "application/json"}
                if key:
                    headers["Idempotency-Key"] = key
                req = urllib.request.Request(base + path, method=method, headers=headers,
                    data=None if body is None else json.dumps(body).encode())
                try:
                    with urllib.request.urlopen(req, timeout=10) as response:
                        return response.status, json.load(response)
                except urllib.error.HTTPError as error:
                    return error.code, None

            def expect(status, method, path, body=None, key=None, who=tenant, credential=admin):
                observed, result = request(method, path, body, key, who, credential)
                assert observed == status, f"{method} {path}: expected {status}, got {observed}"
                return result

            def wait(check, timeout=60):
                deadline = time.monotonic() + timeout
                while time.monotonic() < deadline:
                    try:
                        result = check()
                        if result:
                            return result
                    except (OSError, sqlite3.Error):
                        pass
                    time.sleep(.5)
                raise TimeoutError("fixture readiness or job completion timed out")

            try:
                zones = root / "zones"
                zones.mkdir()
                zonefile = zones / "db.example.test"
                original = ("$ORIGIN example.test.\n$TTL 300\n"
                    "@ IN SOA ns1.example.test. hostmaster.example.test. ( 1 3600 900 604800 300 )\n"
                    "@ IN NS ns1.example.test.\nns1 300 IN A 127.0.0.1\n")
                zonefile.write_text(original)
                control_port = free_port()
                secret = base64.b64encode(secrets.token_bytes(32)).decode()
                key = f'key "fixture" {{ algorithm hmac-sha256; secret "{secret}"; }};'
                rndc_conf = root / "rndc.conf"
                rndc_conf.write_text(key + f'\noptions {{ default-server 127.0.0.1; default-port {control_port}; default-key "fixture"; }};\n')
                rndc_conf.chmod(0o600)
                (root / "named.conf").write_text(f"""
options {{
 directory "{root}";
 pid-file "{root}/named.pid";
 session-keyfile "{root}/session.key";
 managed-keys-directory "{root}";
 listen-on port {dns_port} {{ 127.0.0.1; }};
 listen-on-v6 {{ none; }};
 recursion no;
 dnssec-validation no;
 notify no;
}};
{key}
controls {{ inet 127.0.0.1 port {control_port} allow {{ 127.0.0.1; }} keys {{ "fixture"; }}; }};
zone "example.test" {{ type primary; file "{zonefile}"; }};
""")
                (root / "named.conf").chmod(0o600)
                fail = root / "fail-once"
                wrapper = root / "rndc-fault"
                real_rndc = shlex.quote(os.environ["FP_BIND_RNDC"])
                wrapper.write_text(f"#!/bin/sh\nset -eu\n{real_rndc} \"$@\"\n"
                    f"if test -f {shlex.quote(str(fail))}; then rm -f {shlex.quote(str(fail))}; exit 1; fi\n")
                wrapper.chmod(0o700)
                bind_env = dict(os.environ, LD_LIBRARY_PATH=os.environ["FP_BIND_LIBS"])
                named = spawn([str(bind_root / "usr/sbin/named"), "-g", "-n", "2",
                               "-c", str(root / "named.conf")], bind_env)

                def answer(name="www"):
                    result = subprocess.run([str(bind_root / "usr/bin/dig"), "@127.0.0.1",
                        "-p", str(dns_port), f"{name}.example.test.", "A", "+short"],
                        env=bind_env, stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=4)
                    return result.stdout.strip()
                wait(lambda: answer("ns1") == b"127.0.0.1")
                server = spawn([api], env)
                wait(lambda: request("GET", "/v1/health")[0] == 200)
                with sqlite3.connect(db) as conn:
                    for tid in (tenant, foreign):
                        conn.execute("INSERT INTO resources VALUES(?,?,?,1,?,NULL)",
                                     (str(uuid.uuid4()), tid, '"PlatformManaged"', '{}'))
                    # Import an existing ready zone. Its authoritative data is
                    # provided by the real BIND process above.
                    conn.execute("""INSERT INTO dns_zones
                        (zone_id,tenant_id,domain,serial,default_ttl,state,last_error,last_probe_result,
                         created_at,updated_at,operation_request_id)
                        VALUES (?,?,?,1,300,'ready',NULL,NULL,'now','now',?)""",
                        (zone, tenant, "example.test", str(uuid.uuid4())))

                def register(name, owner):
                    node = expect(201, "POST", "/v1/nodes/register", {"name": name})
                    path = f"/v1/nodes/{node['node_id']}/tenant"
                    expect(200, "POST", path, {"tenant_id": owner})
                    return node

                primary, other = register("s50-primary", tenant), register("s50-foreign", foreign)
                bind = f"/v1/dns/zones/{zone}/node-binding"
                probe = f"/v1/dns/zones/{zone}/probe"
                body = {"record_name": "ns1", "record_type": "A", "expected_substring": "127.0.0.1"}
                expect(403, "PUT", bind, {"node_id": primary["node_id"]}, credential=other["token"])
                expect(404, "PUT", bind, {"node_id": other["node_id"]}, who=foreign)
                expect(409, "PUT", bind, {"node_id": other["node_id"]})
                expect(200, "PUT", bind, {"node_id": primary["node_id"]})
                expect(200, "PUT", bind, {"node_id": primary["node_id"]})
                expect(409, "PUT", bind, {"node_id": other["node_id"]})
                expect(409, "POST", f"/v1/nodes/{primary['node_id']}/tenant", {"tenant_id": foreign})
                expect(409, "POST", f"/v1/dns/zones/{zone}/records",
                       {"name": "new", "record_type": "A", "value": "192.0.2.11"}, str(uuid.uuid4()))
                expect(404, "POST", probe, body, str(uuid.uuid4()), who=foreign)

                # Restart the API to verify the binding survives process lifetime.
                server.terminate()
                server.wait(timeout=15)
                server = spawn([api], env)
                wait(lambda: request("GET", "/v1/health")[0] == 200)
                expect(200, "PUT", bind, {"node_id": primary["node_id"]})

                key = str(uuid.uuid4())
                result = expect(202, "POST", probe, body, key)
                replay = expect(202, "POST", probe, body, key)
                job_id = result["job"]["id"]
                assert replay["job"]["id"] == job_id
                claim = expect(200, "POST", "/v1/jobs/claim", {"node_id": other["node_id"]},
                               credential=other["token"])
                assert claim["job"] is None, "foreign node claimed bound probe"

                def start_agent(node):
                    child = {k: v for k, v in env.items() if k != "FUSIONPANEL_ADMIN_TOKEN"}
                    child.update(FUSIONPANEL_AGENT_MODE="http", FUSIONPANEL_API_URL=base,
                        FUSIONPANEL_NODE_ID=node["node_id"], FUSIONPANEL_NODE_TOKEN=node["token"],
                        FUSIONPANEL_DNS_PROBE_ADDR=f"127.0.0.1:{dns_port}",
                        FUSIONPANEL_DNS_ZONES_DIR=str(zones),
                        FUSIONPANEL_DNS_BOUND_CHECKZONE=os.environ["FP_BIND_CHECKZONE"],
                        FUSIONPANEL_DNS_BOUND_RNDC=str(wrapper),
                        FUSIONPANEL_DNS_BOUND_RNDC_CONF=str(rndc_conf),
                        LD_LIBRARY_PATH=os.environ["FP_BIND_LIBS"])
                    return spawn([agent], child)

                start_agent(other)
                start_agent(primary)

                def completed(job, expected):
                    def check():
                        record = expect(200, "GET", f"/v1/jobs/{job}")["job"]
                        assert record["state"] not in ("failed", "cancelled"), "probe job failed"
                        if record["state"] == "succeeded":
                            assert record["worker_id"] == primary["node_id"]
                            current = expect(200, "GET", f"/v1/dns/zones/{zone}")["zone"]
                            return expected in (current["last_probe_result"] or "")
                        return False
                    wait(check, 90)

                completed(job_id, "127.0.0.1")  # real read-only probe

                def apply(serial, address, idem=None, who=tenant):
                    return request("POST", f"/v1/dns/zones/{zone}/apply-bound",
                        {"expected_serial": serial, "records": [
                            {"name": "www", "record_type": "A", "value": address, "ttl": 300}
                        ]}, idem or str(uuid.uuid4()), who)

                assert apply(1, "192.0.2.20", who=foreign)[0] == 404
                key = str(uuid.uuid4())
                status, result = apply(1, "192.0.2.20", key)
                assert status == 202
                status, replay = apply(1, "192.0.2.20", key)
                assert status == 202 and replay["job"]["id"] == result["job"]["id"]
                assert apply(1, "192.0.2.30")[0] == 409, "stale serial accepted"

                def job_state(job_id, state):
                    def check():
                        job = expect(200, "GET", f"/v1/jobs/{job_id}")["job"]
                        if job["state"] in ("failed", "cancelled", "succeeded"):
                            assert job["state"] == state, f"expected {state}, got {job['state']}"
                            assert job["worker_id"] == primary["node_id"]
                            return True
                        return False
                    wait(check, 90)

                job_state(result["job"]["id"], "succeeded")
                wait(lambda: answer() == b"192.0.2.20")
                installed = zonefile.read_bytes()
                assert b"www 300 IN A 192.0.2.20" in installed
                assert not list(zones.glob("*.fp-rollback"))
                # The wrapper executes the real rndc reload, then injects a
                # failure once. The agent must reload and verify the old zone.
                fail.touch()
                status, result = apply(2, "192.0.2.30")
                assert status == 202
                job_state(result["job"]["id"], "failed")
                assert not fail.exists(), "reload fault was not reached"
                wait(lambda: answer() == b"192.0.2.20")
                assert zonefile.read_bytes() == installed, "rollback file differs"
                assert not list(zones.glob("*.fp-rollback"))
                def failed_state():
                    current = expect(200, "GET", f"/v1/dns/zones/{zone}")["zone"]
                    return current["state"] == "failed"
                wait(failed_state)
                print("Real bound DNS apply, authoritative verification, idempotency, tenant and "
                      "serial fencing, injected reload failure and verified BIND rollback passed")
            finally:
                for process in reversed(processes):
                    if process.poll() is None:
                        process.terminate()
                        try:
                            process.wait(timeout=10)
                        except subprocess.TimeoutExpired:
                            process.kill()
                            process.wait()


if __name__ == "__main__":
    main()
