"""Run a real, fixed local compiler fixture and persist its output for SSE.

The API's build trigger currently simulates execution. This fixture exercises
the browser stream with a separate real compilation, without claiming that the
production CI/CD executor ran.
"""
import os
from pathlib import Path
import sqlite3
import subprocess
import sys
import time
import uuid

directory = Path(os.environ["FP_S44_DIR"])
build = str(uuid.UUID(sys.argv[1]))
deadline = time.monotonic() + 60
database = os.environ["FP_S44_DATABASE"]


def update(sql, args):
    with sqlite3.connect(database, timeout=5) as db:
        if db.execute(sql, args).rowcount != 1:
            raise RuntimeError("Missing fixture build")


def append(text):
    update("UPDATE cicd_builds SET build_logs = build_logs || ? WHERE id = ?", (text, build))


update(
    "UPDATE cicd_builds SET status = 'running', build_logs = ?, image_digest = NULL WHERE id = ?",
    ("Local compiler fixture ready.\n", build),
)
(directory / "ready").touch()
while not (directory / "start").exists():
    if time.monotonic() >= deadline:
        raise SystemExit("Browser did not start the build")
    time.sleep(0.1)

source = directory / "fixture.c"
source.write_text('#include <stdio.h>\nint main(void) { puts("FP_STREAM_UPDATE"); return 0; }\n')
append("Compiling fixture with cc.\n")
try:
    result = subprocess.run(
        ["cc", "-Wall", "-Wextra", "-Werror", str(source), "-o", str(directory / "fixture")],
        capture_output=True, timeout=15, check=False,
    )
    append(result.stdout[:32768].decode(errors="replace") + result.stderr[:32768].decode(errors="replace"))
    result.check_returncode()
    output = subprocess.run([str(directory / "fixture")], capture_output=True, timeout=5, check=True)
    append(output.stdout[:32768].decode(errors="replace"))
    update("UPDATE cicd_builds SET status = 'succeeded', exit_code = 0 WHERE id = ?", (build,))
except Exception:
    append("Local compiler fixture failed.\n")
    update("UPDATE cicd_builds SET status = 'failed', exit_code = 1 WHERE id = ?", (build,))
    raise
