"""Verify the fixture's RSA-SHA256 DKIM signature using its authoritative DNS TXT."""
import base64
import hashlib
from pathlib import Path
import re
import socket
import struct
import subprocess
import tempfile


def dns_public_key(host):
    name = "default._domainkey.mail-e2e.local"
    labels = b"".join(bytes([len(part)]) + part.encode() for part in name.split(".")) + b"\0"
    query = struct.pack("!HHHHHH", 0xD150, 0, 1, 0, 0, 0) + labels + struct.pack("!HH", 16, 1)
    with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as sock:
        sock.settimeout(3)
        sock.sendto(query, (host, 5353))
        data, _ = sock.recvfrom(4096)
    ident, flags, questions, answers, _, _ = struct.unpack_from("!HHHHHH", data)
    assert ident == 0xD150 and flags & 0x8000 and flags & 0x0400 and not flags & 0x000F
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
    assert kind == 16 and cls == 1
    pos += 10
    end = pos + length
    assert end <= len(data)
    chunks = []
    while pos < end:
        size = data[pos]
        pos += 1
        assert pos + size <= end
        chunks.append(data[pos:pos + size])
        pos += size
    tags = parse_tags(b"".join(chunks))
    assert tags[b"v"] == b"DKIM1" and tags[b"k"] == b"rsa"
    return base64.b64decode(tags[b"p"], validate=True)


def parse_tags(value):
    tags = {}
    for part in value.split(b";"):
        if not part.strip():
            continue
        name, val = part.strip().split(b"=", 1)
        assert name not in tags
        tags[name] = re.sub(rb"\s+", b"", val)
    return tags


def canonical_header(header):
    name, value = header.split(b":", 1)
    value = re.sub(rb"\r\n[ \t]+", b" ", value)
    value = re.sub(rb"[ \t]+", b" ", value).strip(b" \t")
    return name.lower() + b":" + value


def canonical_body(body):
    lines = []
    for line in body.split(b"\r\n"):
        line = re.sub(rb"[ \t]+", b" ", line).rstrip(b" ")
        lines.append(line)
    while lines and not lines[-1]:
        lines.pop()
    return b"\r\n".join(lines) + b"\r\n" if lines else b""


def verify(raw, host):
    header_block, body = raw.split(b"\r\n\r\n", 1)
    headers = re.split(rb"\r\n(?![ \t])", header_block)
    signatures = [h for h in headers if h.split(b":", 1)[0].lower() == b"dkim-signature"]
    assert len(signatures) == 1, "Expected exactly one DKIM signature"
    signature = signatures[0]
    tags = parse_tags(signature.split(b":", 1)[1])
    assert tags[b"a"] == b"rsa-sha256" and tags[b"c"] == b"relaxed/relaxed"
    assert tags[b"d"] == b"mail-e2e.local" and tags[b"s"] == b"default"
    assert base64.b64encode(hashlib.sha256(canonical_body(body)).digest()) == tags[b"bh"], "DKIM body hash mismatch"
    names = tags[b"h"].lower().split(b":")
    assert b"from" in names and b"subject" in names
    used = set()
    signed = []
    for name in names:
        for index in range(len(headers) - 1, -1, -1):
            if index not in used and headers[index].split(b":", 1)[0].lower() == name:
                used.add(index)
                signed.append(canonical_header(headers[index]))
                break
        # DKIM permits oversigning absent headers.
    empty_signature = re.sub(rb"(?i)(\bb=)[^;]*", rb"\1", signature)
    signed.append(canonical_header(empty_signature))
    content = b"\r\n".join(signed)
    sig = base64.b64decode(tags[b"b"], validate=True)
    public = base64.b64encode(dns_public_key(host)).decode()
    pem = "-----BEGIN PUBLIC KEY-----\n" + "\n".join(public[i:i+64] for i in range(0, len(public), 64)) + "\n-----END PUBLIC KEY-----\n"
    with tempfile.TemporaryDirectory(prefix="s50-dkim-") as directory:
        key_path, sig_path = Path(directory) / "public.pem", Path(directory) / "signature"
        key_path.write_text(pem)
        sig_path.write_bytes(sig)

        def check(data):
            return subprocess.run(["openssl", "dgst", "-sha256", "-verify", str(key_path),
                                   "-signature", str(sig_path)], input=data, stdout=subprocess.PIPE,
                                  stderr=subprocess.PIPE, timeout=10).returncode

        assert check(content) == 0, "DKIM RSA signature invalid"
        assert check(content + b"tampered") != 0, "Tampered DKIM signature accepted"
    assert hashlib.sha256(canonical_body(body + b"tampered")).digest() != hashlib.sha256(canonical_body(body)).digest()
