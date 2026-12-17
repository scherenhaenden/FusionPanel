"""Controlled test producer for the persisted build-log stream."""
import sqlite3
import sys
import uuid

build_id = str(uuid.UUID(sys.argv[1]))
with sqlite3.connect("/opt/fp-s44/panel.sqlite", timeout=5) as db:
    result = db.execute(
        "UPDATE cicd_builds SET build_logs = build_logs || ? WHERE id = ?",
        ("\nFP_STREAM_UPDATE\n", build_id),
    )
    if result.rowcount != 1:
        raise SystemExit("Expected exactly one fixture build")
