#!/usr/bin/env python3
"""Create or verify an ephemeral signed build statement for package contents."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess

SUBJECTS = ("usr/bin/fusionpanel-api", "usr/bin/fusionpanel-cli")
PREDICATE = "https://slsa.dev/provenance/v1"
BUILD_TYPE = "https://github.com/scherenhaenden/FusionPanel/buildtypes/deb-fixture/v1"
BUILDER = "https://github.com/scherenhaenden/FusionPanel/actions"
REPOSITORY = "https://github.com/scherenhaenden/FusionPanel"


def sha256(path):
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def subjects(package, root):
    return [{"name": "fusionpanel.deb", "digest": {"sha256": sha256(package)}}] + [
        {"name": name, "digest": {"sha256": sha256(root / name)}} for name in SUBJECTS
    ]


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("mode", choices=("create", "verify"))
    parser.add_argument("--statement", type=Path, required=True)
    parser.add_argument("--package", type=Path, required=True)
    parser.add_argument("--root", type=Path, required=True)
    parser.add_argument("--source", required=True)
    parser.add_argument("--build-bin", type=Path)
    parser.add_argument("--invocation", required=True)
    args = parser.parse_args()
    if not re.fullmatch(r"https://github\.com/scherenhaenden/FusionPanel/actions/runs/[0-9]+", args.invocation):
        raise SystemExit("invalid expected invocation")
    if not re.fullmatch(r"[a-f0-9]{40}", args.source):
        raise SystemExit("invalid expected source commit")
    package_source = subprocess.check_output(
        ["dpkg-deb", "-f", str(args.package), "X-FusionPanel-Source-Commit"], text=True
    ).strip()
    if package_source != args.source:
        raise SystemExit("package source commit mismatch")
    expected = subjects(args.package, args.root)
    if args.mode == "create":
        if not args.build_bin:
            raise SystemExit("compiled binary directory required")
        for name in SUBJECTS:
            if sha256(args.root / name) != sha256(args.build_bin / Path(name).name):
                raise SystemExit("packaged binary differs from compiled output")
        statement = {
            "_type": "https://in-toto.io/Statement/v1",
            "subject": expected,
            "predicateType": PREDICATE,
            "predicate": {
                "buildDefinition": {
                    "buildType": BUILD_TYPE,
                    "externalParameters": {"repository": REPOSITORY, "sourceCommit": args.source},
                    "resolvedDependencies": [{"uri": "git+" + REPOSITORY,
                                               "digest": {"gitCommit": args.source}}],
                },
                "runDetails": {"builder": {"id": BUILDER}, "metadata": {"invocationId": args.invocation}},
            },
        }
        args.statement.write_text(json.dumps(statement, indent=2, sort_keys=True) + "\n")
    else:
        statement = json.loads(args.statement.read_text())
        if statement.get("_type") != "https://in-toto.io/Statement/v1" or statement.get("predicateType") != PREDICATE:
            raise SystemExit("unexpected statement type")
        definition = statement["predicate"]["buildDefinition"]
        if (definition["buildType"] != BUILD_TYPE or
                definition["externalParameters"] != {"repository": REPOSITORY, "sourceCommit": args.source} or
                definition["resolvedDependencies"] != [{"uri": "git+" + REPOSITORY,
                                                         "digest": {"gitCommit": args.source}}]):
            raise SystemExit("source provenance mismatch")
        details = statement["predicate"]["runDetails"]
        if details != {"builder": {"id": BUILDER}, "metadata": {"invocationId": args.invocation}}:
            raise SystemExit("builder or invocation mismatch")
        if statement.get("subject") != expected:
            raise SystemExit("package or binary digest mismatch")
        print("PASS: package and binary digests match the signed source statement")


if __name__ == "__main__":
    main()
