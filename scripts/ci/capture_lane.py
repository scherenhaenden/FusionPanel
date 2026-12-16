#!/usr/bin/env python3
"""Stream a CI command and retain only non-sensitive execution evidence."""

import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess
import sys
import time


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--lane", required=True, choices=("compile", "test", "fixture"))
    parser.add_argument("--output", required=True, type=Path)
    parser.add_argument("command", nargs=argparse.REMAINDER)
    args = parser.parse_args()
    command = args.command[1:] if args.command[:1] == ["--"] else args.command
    if not command:
        parser.error("a command is required")

    revision = subprocess.check_output(["git", "rev-parse", "HEAD"], text=True).strip()
    digest = hashlib.sha256()
    counts = {"passed": 0, "failed": 0, "ignored": 0}
    started = time.monotonic()
    try:
        with subprocess.Popen(command, stdout=subprocess.PIPE, stderr=subprocess.STDOUT) as process:
            for line in process.stdout:
                digest.update(line)
                sys.stdout.buffer.write(line)
                sys.stdout.buffer.flush()
                for key in counts:
                    counts[key] += sum(int(n) for n in re.findall(rb"(\d+) " + key.encode() + rb"\b", line))
            result = process.wait()
    except OSError:
        # Do not include command arguments or exception details in the artifact.
        result = 127
    evidence = {
        "revision": revision,
        "lane": args.lane,
        "exit_code": result,
        "duration_seconds": round(time.monotonic() - started, 3),
        "output_sha256": digest.hexdigest(),
        "test_counts": counts,
    }
    args.output.parent.mkdir(parents=True, exist_ok=True)
    temporary = args.output.with_suffix(".tmp")
    temporary.write_text(json.dumps(evidence, indent=2) + "\n")
    temporary.replace(args.output)
    return result if 0 <= result <= 255 else 1


if __name__ == "__main__":
    sys.exit(main())
