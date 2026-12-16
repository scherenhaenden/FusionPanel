#!/usr/bin/env python3
"""Exercise product mail provisioning with local Postfix and Dovecot."""
import email
from email.message import EmailMessage
import imaplib
import os
from pathlib import Path
import secrets
import smtplib
import socket
import sqlite3
import ssl
import subprocess
import tempfile
import time
import urllib.error
import urllib.request
import uuid
import json

DOMAIN = "mail-e2e.local"
MAIL_ROOT = Path("/var/lib/fusionpanel/mail")


def run(*args, **kwargs):
    return subprocess.run(args, check=True, stdout=subprocess.PIPE,
                          stderr=subprocess.PIPE, timeout=30, **kwargs).stdout


def wait(check, seconds=90):
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        try:
            value = check()
            if value:
                return value
        except (OSError, EOFError, sqlite3.Error):
            pass
        time.sleep(0.5)
    raise TimeoutError("mail product fixture timed out")


def main():
    # The outer workflow runs this only inside its labeled, networkless container.
    with tempfile.TemporaryDirectory(prefix="fp-s50-product-") as directory:
        root = Path(directory)
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            port = sock.getsockname()[1]
        base = f"http://127.0.0.1:{port}"
        tenant, admin = str(uuid.uuid4()), secrets.token_urlsafe(32)
        passwords = {name: secrets.token_urlsafe(24) for name in ("alice", "bob")}
        db = root / "panel.sqlite"
        reload_script = root / "reload-mail"
        reload_script.write_text("""#!/bin/sh
set -eu
chown -R vmail:vmail /var/lib/fusionpanel/mail/vmail
chgrp dovecot /var/lib/fusionpanel/mail/dovecot/users
chmod 0640 /var/lib/fusionpanel/mail/dovecot/users
postfix check >/dev/null 2>&1
doveconf -n >/dev/null 2>&1
postfix reload >/dev/null 2>&1
doveadm reload >/dev/null 2>&1
""")
        reload_script.chmod(0o700)
        env = dict(os.environ, FUSIONPANEL_ADMIN_TOKEN=admin,
                   FUSIONPANEL_LISTEN=f"127.0.0.1:{port}",
                   FUSIONPANEL_DATABASE_URL=str(db), FUSIONPANEL_COOKIE_SECURE="false",
                   FUSIONPANEL_MAIL_ROOT=str(MAIL_ROOT), FUSIONPANEL_MAIL_POSTMAP_CMD="postmap",
                   FUSIONPANEL_MAIL_RELOAD_CMD=str(reload_script))
        processes = []
        with (root / "services.log").open("w+") as log:
            def spawn(path, child_env):
                p = subprocess.Popen([path], env=child_env, stdout=log, stderr=log)
                processes.append(p)
                return p

            def request(method, path, body=None, key=None, credential=admin):
                headers = {"Authorization": "Bearer " + credential,
                           "X-FusionPanel-Tenant-ID": tenant, "Content-Type": "application/json"}
                if key:
                    headers["Idempotency-Key"] = key
                req = urllib.request.Request(base + path, method=method, headers=headers,
                    data=None if body is None else json.dumps(body).encode())
                try:
                    with urllib.request.urlopen(req, timeout=10) as response:
                        return response.status, json.load(response)
                except urllib.error.HTTPError as error:
                    return error.code, None

            def expect(status, method, path, body=None, key=None, credential=admin):
                code, result = request(method, path, body, key, credential)
                assert code == status, f"{method} {path}: expected {status}, got {code}"
                return result

            try:
                spawn("/tmp/fusionpanel-api", env)
                wait(lambda: request("GET", "/v1/health")[0] == 200)
                with sqlite3.connect(db) as conn:
                    conn.execute("INSERT INTO resources VALUES(?,?,?,1,?,NULL)",
                                 (str(uuid.uuid4()), tenant, '"PlatformManaged"', '{}'))
                node = expect(201, "POST", "/v1/nodes/register", {"name": "mail-primary"})
                other = expect(201, "POST", "/v1/nodes/register", {"name": "mail-other"})

                def job_done(job_id):
                    def check():
                        job = expect(200, "GET", f"/v1/jobs/{job_id}")["job"]
                        assert job["state"] not in ("failed", "cancelled"), "mail agent job failed"
                        if job["state"] == "succeeded":
                            assert job["worker_id"] == node["node_id"]
                            return True
                        return False
                    wait(check)

                domain = expect(202, "POST", "/v1/mail/domains",
                    {"domain": DOMAIN, "node_id": node["node_id"]}, str(uuid.uuid4()))
                claim = expect(200, "POST", "/v1/jobs/claim", {"node_id": other["node_id"]},
                               credential=other["token"])
                assert claim["job"] is None, "foreign node claimed mail job"
                child = {k: v for k, v in env.items() if k != "FUSIONPANEL_ADMIN_TOKEN"}
                child.update(FUSIONPANEL_AGENT_MODE="http", FUSIONPANEL_API_URL=base,
                             FUSIONPANEL_NODE_ID=node["node_id"], FUSIONPANEL_NODE_TOKEN=node["token"])
                spawn("/tmp/fusionpanel-agent", child)
                job_done(domain["job"]["id"])
                domain_id = domain["domain"]["id"]
                for name, password in passwords.items():
                    result = expect(202, "POST", f"/v1/mail/domains/{domain_id}/mailboxes",
                        {"local_part": name, "password": password}, str(uuid.uuid4()))
                    job_done(result["job"]["id"])

                context = ssl.create_default_context(cafile="/etc/ssl/mail/cert.pem")

                def send(subject):
                    message = EmailMessage()
                    message["From"] = f"alice@{DOMAIN}"
                    message["To"] = f"bob@{DOMAIN}"
                    message["Subject"] = subject
                    message["Message-ID"] = f"<{subject}@{DOMAIN}>"
                    message.set_content("FusionPanel isolated mail qualification.")
                    with smtplib.SMTP("127.0.0.1", 587, timeout=10) as smtp:
                        smtp.ehlo()
                        smtp._host = "mail.mail-e2e.local"
                        smtp.starttls(context=context)
                        smtp.ehlo()
                        smtp.login(f"alice@{DOMAIN}", passwords["alice"])
                        assert not smtp.send_message(message)

                def search(subject, password=None):
                    with imaplib.IMAP4("127.0.0.1", 143, timeout=10) as imap:
                        imap.host = "mail.mail-e2e.local"
                        imap.starttls(ssl_context=context)
                        imap.login(f"bob@{DOMAIN}", password or passwords["bob"])
                        assert imap.select("INBOX", readonly=True)[0] == "OK"
                        status, data = imap.search(None, "SUBJECT", f'"{subject}"')
                        assert status == "OK"
                        ids = data[0].split()
                        if ids:
                            status, content = imap.fetch(ids[0], "(RFC822)")
                            assert status == "OK"
                            raw = next(x[1] for x in content if isinstance(x, tuple))
                            msg = email.message_from_bytes(raw)
                            assert msg["Message-ID"] == f"<{subject}@{DOMAIN}>"
                            assert "isolated mail qualification" in msg.get_payload()
                        return len(ids)

                send("before-snapshot")
                wait(lambda: search("before-snapshot") == 1)
                try:
                    search("before-snapshot", "invalid-password")
                except imaplib.IMAP4.error:
                    pass
                else:
                    raise AssertionError("Invalid mailbox password accepted")

                # Restore is a fixture-level Maildir operation, with Dovecot stopped.
                archive = root / "maildir.tar"
                with archive.open("wb") as stream:
                    subprocess.run(["tar", "-C", str(MAIL_ROOT / "vmail"), "-cf", "-", DOMAIN],
                                   stdout=stream, stderr=subprocess.PIPE, check=True, timeout=30)
                assert 0 < archive.stat().st_size < 10 * 1024 * 1024
                send("after-snapshot")
                wait(lambda: search("after-snapshot") == 1)
                run("dovecot", "stop")
                (MAIL_ROOT / "vmail" / DOMAIN).rename(root / "pre-restore")
                with archive.open("rb") as stream:
                    subprocess.run(["tar", "-C", str(MAIL_ROOT / "vmail"), "-xf", "-"],
                                   stdin=stream, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                                   check=True, timeout=30)
                run("chown", "-R", "vmail:vmail", str(MAIL_ROOT / "vmail" / DOMAIN))
                # Dovecot's daemon can retain stderr, so do not give it a pipe.
                subprocess.run(["dovecot"], check=True, stdout=subprocess.DEVNULL,
                               stderr=subprocess.DEVNULL, timeout=30)
                wait(lambda: search("before-snapshot") == 1)
                assert search("after-snapshot") == 0
                send("after-restore")
                wait(lambda: search("after-restore") == 1)
                print("Product API/agent mail provisioning, node targeting, authenticated SMTP/IMAP, "
                      "invalid login rejection and fixture Maildir restore passed")
            finally:
                for p in reversed(processes):
                    if p.poll() is None:
                        p.terminate()
                        try:
                            p.wait(timeout=10)
                        except subprocess.TimeoutExpired:
                            p.kill()
                            p.wait()


if __name__ == "__main__":
    main()
