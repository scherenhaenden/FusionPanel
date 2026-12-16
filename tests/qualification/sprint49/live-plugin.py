#!/usr/bin/env python3
"""Exercise the API, signed WASM sandbox and durable hook dispatcher locally."""
import base64
import datetime
import hashlib
import json
import os
from pathlib import Path
import socket
import sqlite3
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.request
import uuid


def leb(n):
    out = bytearray()
    while n >= 128:
        out.append((n & 127) | 128)
        n >>= 7
    return bytes(out + bytes([n]))


def name(s):
    b = s.encode()
    return leb(len(b)) + b


def section(kind, data):
    return bytes([kind]) + leb(len(data)) + data


def sample_wasm(import_host=False):
    # alloc returns offset 1024. on_event returns zero only if the input
    # begins with the opening brace of a JSON object.
    types = bytes.fromhex("02 60 01 7f 01 7f 60 02 7f 7f 01 7f")
    imports = b""
    shift = 0
    if import_host:
        imports = section(2, b"\x01" + name("wasi_snapshot_preview1") + name("fd_write") + b"\x00\x00")
        shift = 1
    exports = (b"\x03" + name("memory") + b"\x02\x00"
               + name("alloc") + b"\x00" + leb(shift)
               + name("on_event") + b"\x00" + leb(shift + 1))
    alloc = bytes.fromhex("00 41 80 08 0b")
    event = bytes.fromhex("00 20 00 2d 00 00 41 fb 00 47 0b")
    code = b"\x02" + leb(len(alloc)) + alloc + leb(len(event)) + event
    return (b"\x00asm\x01\x00\x00\x00" + section(1, types) + imports
            + section(3, b"\x02\x00\x01") + section(5, b"\x01\x00\x01")
            + section(7, exports) + section(10, code))


def openssl(*args):
    return subprocess.check_output(["openssl", *args], stderr=subprocess.DEVNULL)


def main():
    binary = Path(sys.argv[1]).resolve()
    tenant, plugin_id = str(uuid.uuid4()), str(uuid.uuid4())
    token = "fixture-only-admin-token"
    with tempfile.TemporaryDirectory(prefix="fp-s49-plugin-") as tmp:
        root = Path(tmp)
        key = root / "key.pem"
        openssl("genpkey", "-algorithm", "ED25519", "-out", str(key))
        public = openssl("pkey", "-in", str(key), "-pubout", "-outform", "DER")[-32:].hex()
        policy = {"fixture": {"public_key_hex": public, "hooks": ["on_site_create"], "ui_slots": ["dashboard"]}}

        def signed(wasm, hook="on_site_create", ident=None):
            manifest = {
                "id": ident or str(uuid.uuid4()), "name": "Fixture", "version": "1",
                "key_id": "fixture", "hooks": [hook],
                "runtime": {"kind": "wasm", "sha256": hashlib.sha256(wasm).hexdigest()},
                "ui": [{"slot": "dashboard", "label": "Fixture"}],
            }
            payload = root / "manifest.json"
            payload.write_bytes(json.dumps(manifest, separators=(",", ":"), ensure_ascii=False).encode())
            sig = openssl("pkeyutl", "-sign", "-rawin", "-inkey", str(key), "-in", str(payload))
            return {"manifest": manifest, "signature_hex": sig.hex(), "wasm_base64": base64.b64encode(wasm).decode()}

        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            port = sock.getsockname()[1]
        db = root / "panel.sqlite"
        env = dict(os.environ, FUSIONPANEL_ADMIN_TOKEN=token,
                   FUSIONPANEL_LISTEN=f"127.0.0.1:{port}", FUSIONPANEL_DATABASE_URL=str(db),
                   FUSIONPANEL_PLUGIN_TRUSTED_KEYS=json.dumps(policy),
                   FUSIONPANEL_EXTERNAL_HOSTS="raw.githubusercontent.com")
        with (root / "api.log").open("w+") as log:
            proc = subprocess.Popen([str(binary)], env=env, stdout=log, stderr=log)
            try:
                base = f"http://127.0.0.1:{port}"

                def request(path, data=None):
                    req = urllib.request.Request(base + path, data=None if data is None else json.dumps(data).encode(),
                        headers={"Authorization": "Bearer " + token, "X-FusionPanel-Tenant-ID": tenant,
                                 "Content-Type": "application/json"})
                    try:
                        with urllib.request.urlopen(req, timeout=25) as response:
                            return response.status, json.load(response)
                    except urllib.error.HTTPError as error:
                        return error.code, error.read().decode()

                for _ in range(120):
                    if proc.poll() is not None:
                        log.seek(0)
                        raise RuntimeError("API exited: " + log.read())
                    try:
                        if request("/v1/health")[0] == 200:
                            break
                    except OSError:
                        pass
                    time.sleep(0.25)
                else:
                    raise RuntimeError("API startup timed out")
                with sqlite3.connect(db, timeout=5) as conn:
                    # Admin tenant context requires an existing tenant resource.
                    conn.execute("INSERT INTO resources VALUES(?,?,?,1,?,NULL)",
                                 (str(uuid.uuid4()), tenant, '"PlatformManaged"', '{}'))
                bundle = signed(sample_wasm(), ident=plugin_id)
                assert request("/v1/plugins", bundle)[0] == 200, "signed install failed"
                invalid = dict(bundle, signature_hex="00" * 64)
                assert request("/v1/plugins", invalid)[0] == 400, "unsigned plugin accepted"
                assert request("/v1/plugins", signed(sample_wasm(), "on_alert_fire"))[0] == 400, "excess hook accepted"
                invocation = {"hook": "on_site_create", "delivery_id": str(uuid.uuid4()), "event": {"site": "fixture"}}
                assert request(f"/v1/plugins/{plugin_id}/invoke", invocation)[0] == 200, "WASM hook failed"
                imported = signed(sample_wasm(import_host=True))
                imported_id = imported["manifest"]["id"]
                assert request("/v1/plugins", imported)[0] == 200, "signed import fixture installation failed"
                assert request(f"/v1/plugins/{imported_id}/invoke", invocation)[0] == 400, "host import was linked"
                # Remove the negative fixture from dispatch by giving it a later
                # activation time than the event, or it would also receive it.
                with sqlite3.connect(db, timeout=5) as conn:
                    conn.execute("DELETE FROM resources WHERE resource_id=?", (imported_id,))
                    now = datetime.datetime.now(datetime.timezone.utc).isoformat()
                    conn.execute("INSERT INTO plugin_events(id,tenant_id,hook,event_json,occurred_at) VALUES(?,?,?,?,?)",
                                 ("fixture:" + str(uuid.uuid4()), tenant, "on_site_create", '{"site":"fixture"}', now))
                for _ in range(100):
                    with sqlite3.connect(db, timeout=5) as conn:
                        rows = conn.execute("SELECT status,attempts FROM plugin_deliveries WHERE plugin_id=?", (plugin_id,)).fetchall()
                    if rows and rows[0][0] == "completed":
                        break
                    time.sleep(0.25)
                else:
                    raise RuntimeError(f"dispatcher did not complete: {rows}")
                status, extensions = request("/v1/plugin-extensions?slot=dashboard")
                assert status == 200 and any(x["plugin_id"] == plugin_id for x in extensions["extensions"])
                catalog_id = str(uuid.uuid4())
                feed = {"kind": "github", "owner": "scherenhaenden", "repository": "FusionPanel",
                        "commit": os.environ["FP_S49_CATALOG_COMMIT"],
                        "path": "tests/qualification/sprint49/catalog.json"}
                status, catalog = request(f"/v1/catalog/{catalog_id}/sync", {"feed": feed})
                assert status == 200 and catalog["entries"][0]["id"] == "fixture-app", f"Git catalog sync failed: {status} {catalog}"
                status, updated = request(f"/v1/catalog/{catalog_id}/sync",
                                          {"feed": feed, "expected_revision": catalog["revision"]})
                assert status == 200 and updated["revision"] == catalog["revision"] + 1, "catalog refresh failed"
                traversal = dict(feed, path="../catalog.json")
                assert request(f"/v1/catalog/{uuid.uuid4()}/sync", {"feed": traversal})[0] == 400
                print("PASS signed install, WASM isolation, durable dispatch, UI slot and pinned Git catalog sync")
            finally:
                proc.terminate()
                try:
                    proc.wait(timeout=10)
                except subprocess.TimeoutExpired:
                    proc.kill()
                    proc.wait()


if __name__ == "__main__":
    main()
