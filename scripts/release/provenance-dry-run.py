#!/usr/bin/env python3
"""Sign and verify a local release rehearsal with an explicitly supplied Ed25519 key."""
import argparse
import base64
import hashlib
import json
from pathlib import Path
import re
import subprocess
import tempfile

PAYLOAD_TYPE = "application/vnd.in-toto+json"
STATEMENT = "https://in-toto.io/Statement/v1"
PREDICATE = "https://slsa.dev/provenance/v1"


def openssl(*args):
    return subprocess.run(
        ["openssl", *map(str, args)], check=True, capture_output=True, timeout=20
    ).stdout


def public_key_id(key, private=False):
    args = ["pkey", "-in", key, "-pubout", "-outform", "DER"]
    if not private:
        args.insert(1, "-pubin")
    der = openssl(*args)
    # SubjectPublicKeyInfo for an Ed25519 public key.
    if len(der) != 44 or not der.startswith(bytes.fromhex("302a300506032b6570032100")):
        raise ValueError("An Ed25519 key is required")
    return hashlib.sha256(der).hexdigest()


def subjects(paths):
    result = []
    seen = set()
    for path in paths:
        if not path.is_file() or path.is_symlink() or not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9._+-]*", path.name):
            raise ValueError("Invalid artifact")
        if path.name in seen:
            raise ValueError("Duplicate artifact name")
        seen.add(path.name)
        digest = hashlib.sha256()
        with path.open("rb") as stream:
            for chunk in iter(lambda: stream.read(1024 * 1024), b""):
                digest.update(chunk)
        result.append({"name": path.name, "digest": {"sha256": digest.hexdigest()}})
    return sorted(result, key=lambda x: x["name"])


def pae(payload):
    kind = PAYLOAD_TYPE.encode()
    return b"DSSEv1 " + str(len(kind)).encode() + b" " + kind + b" " + str(len(payload)).encode() + b" " + payload


def identity(args):
    if not re.fullmatch(r"[0-9a-f]{40}|[0-9a-f]{64}", args.commit):
        raise ValueError("Invalid commit")
    if not re.fullmatch(r"https://github\.com/[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+", args.repository):
        raise ValueError("Invalid repository")
    if not args.ref.startswith("refs/") or len(args.ref) > 256:
        raise ValueError("Invalid source ref")
    if not re.fullmatch(re.escape(args.repository) + r"/actions/runs/[0-9]+", args.run_url):
        raise ValueError("Invalid workflow run URL")
    return {
        "buildDefinition": {
            "buildType": args.repository + "/blob/" + args.commit + "/scripts/release/provenance-dry-run.py",
            "externalParameters": {"repository": args.repository, "ref": args.ref, "mode": "dry-run"},
            "resolvedDependencies": [{"uri": "git+" + args.repository + "@" + args.ref,
                                      "digest": {"gitCommit": args.commit}}],
        },
        "runDetails": {"builder": {"id": args.repository + "/actions/workflows/s50-release-provenance.yml"},
                       "metadata": {"invocationId": args.run_url}},
    }


def sign(args):
    key_id = public_key_id(args.key, private=True)
    statement = {"_type": STATEMENT, "subject": subjects(args.artifact),
                 "predicateType": PREDICATE, "predicate": identity(args)}
    payload = json.dumps(statement, sort_keys=True, separators=(",", ":")).encode()
    with tempfile.TemporaryDirectory() as tmp:
        message = Path(tmp) / "message"
        message.write_bytes(pae(payload))
        signature = openssl("pkeyutl", "-sign", "-rawin", "-inkey", args.key, "-in", message)
    envelope = {"payloadType": PAYLOAD_TYPE, "payload": base64.b64encode(payload).decode(),
                "signatures": [{"keyid": key_id, "sig": base64.b64encode(signature).decode()}]}
    with args.output.open("x", encoding="utf-8") as stream:
        json.dump(envelope, stream, sort_keys=True, indent=2)
        stream.write("\n")


def verify(args):
    key_id = public_key_id(args.key)
    if args.envelope.stat().st_size > 1024 * 1024:
        raise ValueError("Envelope too large")
    envelope = json.loads(args.envelope.read_text())
    if envelope["payloadType"] != PAYLOAD_TYPE or len(envelope["signatures"]) != 1:
        raise ValueError("Invalid envelope")
    entry = envelope["signatures"][0]
    if entry["keyid"] != key_id:
        raise ValueError("Untrusted signing key")
    payload = base64.b64decode(envelope["payload"], validate=True)
    signature = base64.b64decode(entry["sig"], validate=True)
    with tempfile.TemporaryDirectory() as tmp:
        message, sig = Path(tmp) / "message", Path(tmp) / "signature"
        message.write_bytes(pae(payload))
        sig.write_bytes(signature)
        openssl("pkeyutl", "-verify", "-rawin", "-pubin", "-inkey", args.key,
                "-in", message, "-sigfile", sig)
    statement = json.loads(payload)
    if (statement.get("_type") != STATEMENT or statement.get("predicateType") != PREDICATE
            or statement.get("subject") != subjects(args.artifact)
            or statement.get("predicate") != identity(args)):
        raise ValueError("Statement does not match the expected artifacts and source")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    for name in ("sign", "verify"):
        command = commands.add_parser(name)
        command.add_argument("--key", required=True, type=Path,
                             help="Private key for sign, trusted public key for verify")
        command.add_argument("--artifact", required=True, action="append", type=Path)
        for option in ("commit", "repository", "ref", "run-url"):
            command.add_argument("--" + option, required=True)
        command.add_argument("--output" if name == "sign" else "--envelope", required=True, type=Path)
    args = parser.parse_args()
    try:
        (sign if args.command == "sign" else verify)(args)
    except (ValueError, KeyError, TypeError, OSError, subprocess.SubprocessError) as error:
        # OpenSSL diagnostics can include key paths. Never emit key material.
        parser.exit(1, "Provenance " + args.command + " failed: " + type(error).__name__ + "\n")
    print("Dry-run provenance " + args.command + " succeeded")


if __name__ == "__main__":
    main()
