#!/usr/bin/env python3
"""Real loopback DNS and mail restore rehearsal inside disposable containers."""
import email
from email.message import EmailMessage
import hashlib
import imaplib
import io
import os
from pathlib import Path
import secrets
import smtplib
import socket
import ssl
import struct
import subprocess
import sys
import tarfile
import time

from dkim_verify import verify as verify_dkim

DOMAIN = "mail-e2e.local"
MAIL = os.environ["FP_S50_MAIL"]
DNS = os.environ["FP_S50_DNS"]
SCRATCH = Path(os.environ["FP_S50_SCRATCH"])
SMTP_PORT = 587
IMAP_PORT = 143
DNS_PORT = 5353
MAIL_HOST = os.environ["FP_S50_MAIL_HOST"]
DNS_HOST = os.environ["FP_S50_DNS_HOST"]


def docker(*args, data=None, stdout=subprocess.PIPE):
    return subprocess.run(["docker", *args], input=data, stdout=stdout,
                          stderr=subprocess.PIPE, check=True, timeout=60).stdout


def execute(command, data=None):
    return docker("exec", "-i", MAIL, "sh", "-ec", command, data=data)


def retry(action, seconds=40):
    deadline = time.monotonic() + seconds
    while True:
        try:
            return action()
        except (OSError, EOFError, imaplib.IMAP4.error, AssertionError, subprocess.SubprocessError):
            if time.monotonic() >= deadline:
                raise
            time.sleep(1)


def wait_value(action, expected):
    def check():
        value = action()
        assert value == expected, f"Expected {expected!r}, got {value!r}"
        return value
    return retry(check)


def dns_answer():
    labels = b"".join(bytes([len(part)]) + part.encode() for part in "www.example.test".split(".")) + b"\0"
    query = struct.pack("!HHHHHH", 0x5101, 0, 1, 0, 0, 0) + labels + struct.pack("!HH", 1, 1)
    with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as sock:
        sock.settimeout(2)
        sock.sendto(query, (DNS_HOST, DNS_PORT))
        data, _ = sock.recvfrom(4096)
    ident, flags, questions, answers, _, _ = struct.unpack_from("!HHHHHH", data)
    assert ident == 0x5101 and flags & 0x8000 and flags & 0x0400 and not flags & 0x000F
    assert questions == 1 and answers == 1

    def skip_name(pos):
        while True:
            length = data[pos]
            if length & 0xC0 == 0xC0:
                return pos + 2
            pos += 1
            if length == 0:
                return pos
            assert length <= 63
            pos += length

    pos = skip_name(12) + 4
    pos = skip_name(pos)
    kind, cls, _, length = struct.unpack_from("!HHIH", data, pos)
    assert kind == 1 and cls == 1 and length == 4
    return socket.inet_ntoa(data[pos + 10:pos + 14])


def dns_restore():
    zone = SCRATCH / "dns" / "example.test.zone"
    original = zone.read_bytes()
    wait_value(dns_answer, "192.0.2.10")
    zone.write_bytes(original.replace(b"192.0.2.10", b"192.0.2.20").replace(b"2026010101", b"2026010102"))
    docker("restart", DNS)
    wait_value(dns_answer, "192.0.2.20")
    zone.write_bytes(original)
    docker("restart", DNS)
    wait_value(dns_answer, "192.0.2.10")
    print("Authoritative BIND zone changed and restored; actual DNS answers verified")


def configure_mail():
    passwords = {name: secrets.token_urlsafe(24) for name in ("alice", "bob")}
    entries = []
    for name, password in passwords.items():
        hashed = subprocess.run(["openssl", "passwd", "-6", "-stdin"],
                                input=(password + "\n").encode(), stdout=subprocess.PIPE,
                                stderr=subprocess.PIPE, check=True, timeout=10).stdout.decode().strip()
        assert hashed.startswith("$6$")
        entries.append(f"{name}@{DOMAIN}:{{SHA512-CRYPT}}{hashed}:5000:5000::/var/lib/fusionpanel/mail/vmail/{DOMAIN}/{name}:")
    files = {
        "postfix/virtual_mailbox_domains": f"{DOMAIN} OK\n",
        "postfix/virtual_mailbox_maps": "".join(f"{n}@{DOMAIN} {DOMAIN}/{n}/\n" for n in passwords),
        "dovecot/users": "\n".join(entries) + "\n",
    }
    archive = io.BytesIO()
    with tarfile.open(fileobj=archive, mode="w") as tar:
        for name, content in files.items():
            raw = content.encode()
            item = tarfile.TarInfo(name)
            item.size, item.mode = len(raw), 0o644
            tar.addfile(item, io.BytesIO(raw))
    execute("tar -C /var/lib/fusionpanel/mail -xf -", archive.getvalue())
    execute(
        "set -e; root=/var/lib/fusionpanel/mail; "
        "postmap \"$root/postfix/virtual_mailbox_domains\"; "
        "postmap \"$root/postfix/virtual_mailbox_maps\"; "
        "mkdir -p \"$root/vmail/mail-e2e.local/alice\" \"$root/vmail/mail-e2e.local/bob\"; "
        "chown -R vmail:vmail \"$root/vmail\"; postfix reload; doveadm reload"
    )
    docker("cp", f"{MAIL}:/etc/ssl/mail/cert.pem", str(SCRATCH / "cert.pem"))
    return passwords


def smtp_ready(context, passwords):
    with smtplib.SMTP(MAIL_HOST, SMTP_PORT, timeout=10) as smtp:
        smtp.ehlo()
        smtp._host = "mail.mail-e2e.local"
        smtp.starttls(context=context)
        smtp.ehlo()
        smtp.login(f"alice@{DOMAIN}", passwords["alice"])
    return True


def submit(context, passwords, subject):
    message = EmailMessage()
    message["From"] = f"alice@{DOMAIN}"
    message["To"] = f"bob@{DOMAIN}"
    message["Subject"] = subject
    message["Message-ID"] = f"<{subject}@{DOMAIN}>"
    message.set_content("Synthetic message for isolated restore qualification.")
    with smtplib.SMTP(MAIL_HOST, SMTP_PORT, timeout=10) as smtp:
        smtp.ehlo()
        smtp._host = "mail.mail-e2e.local"  # hostname verified against the fixture certificate
        smtp.starttls(context=context)
        smtp.ehlo()
        smtp.login(f"alice@{DOMAIN}", passwords["alice"])
        assert not smtp.send_message(message)


def search(context, passwords, subject):
    with imaplib.IMAP4(MAIL_HOST, IMAP_PORT, timeout=10) as imap:
        imap.host = "mail.mail-e2e.local"
        imap.starttls(ssl_context=context)
        imap.login(f"bob@{DOMAIN}", passwords["bob"])
        assert imap.select("INBOX", readonly=True)[0] == "OK"
        status, rows = imap.search(None, "SUBJECT", f'"{subject}"')
        assert status == "OK"
        ids = rows[0].split()
        if ids:
            status, records = imap.fetch(ids[0], "(RFC822)")
            assert status == "OK"
            raw = next(item[1] for item in records if isinstance(item, tuple))
            message = email.message_from_bytes(raw)
            assert message["Message-ID"] == f"<{subject}@{DOMAIN}>"
            assert "Synthetic message" in message.get_payload()
            verify_dkim(raw, DNS_HOST)
        return len(ids)


def mail_restore():
    passwords = configure_mail()
    context = ssl.create_default_context(cafile=str(SCRATCH / "cert.pem"))
    wait_value(lambda: smtp_ready(context, passwords), True)
    wait_value(lambda: search(context, passwords, "before-snapshot"), 0)
    submit(context, passwords, "before-snapshot")
    wait_value(lambda: search(context, passwords, "before-snapshot"), 1)
    try:
        search(context, {**passwords, "bob": "invalid-fixture-password"}, "before-snapshot")
    except imaplib.IMAP4.error:
        pass
    else:
        raise AssertionError("Invalid mailbox password accepted")
    backup = SCRATCH / "maildir.tar"
    with backup.open("wb") as stream:
        docker("exec", MAIL, "tar", "-C", "/var/lib/fusionpanel/mail/vmail", "-cf", "-", DOMAIN, stdout=stream)
    assert 0 < backup.stat().st_size < 10 * 1024 * 1024
    submit(context, passwords, "after-snapshot")
    wait_value(lambda: search(context, passwords, "after-snapshot"), 1)
    # Commands run inside the disposable mail container only.
    with backup.open("rb") as stream:
        subprocess.run(["docker", "exec", "-i", MAIL, "sh", "-ec",
                        "dovecot stop; mv /var/lib/fusionpanel/mail/vmail/mail-e2e.local /tmp/pre-restore-mail; "
                        "tar -C /var/lib/fusionpanel/mail/vmail -xf -; "
                        "chown -R vmail:vmail /var/lib/fusionpanel/mail/vmail/mail-e2e.local; /usr/sbin/dovecot"],
                       stdin=stream, stdout=subprocess.PIPE, stderr=subprocess.PIPE, check=True, timeout=60)
    wait_value(lambda: search(context, passwords, "before-snapshot"), 1)
    assert search(context, passwords, "after-snapshot") == 0
    submit(context, passwords, "after-restore")
    wait_value(lambda: search(context, passwords, "after-restore"), 1)
    print("Postfix STARTTLS/SASL, DKIM signature and tamper rejection, Dovecot IMAP, invalid login rejection and Maildir restore verified")


if __name__ == "__main__":
    dns_restore()
    mail_restore()
