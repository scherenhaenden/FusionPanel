"""Add the fixture operator's tenant-scoped binding."""
import json
import os
import sqlite3
import sys
import uuid

user = str(uuid.UUID(sys.argv[1]))
tenant = str(uuid.UUID(sys.argv[2]))
with sqlite3.connect(os.environ["FP_S44_DATABASE"], timeout=5) as db:
    row = db.execute(
        "SELECT role_json FROM role_bindings WHERE user_id = ? AND scope_json = ?",
        (user, '{"type":"global"}'),
    ).fetchone()
    if row is None:
        raise SystemExit("Missing bootstrap global binding")
    db.execute(
        "INSERT INTO role_bindings (user_id, role_json, scope_json) VALUES (?, ?, ?)",
        (user, row[0], json.dumps({"type": "tenant", "tenant_id": tenant}, separators=(",", ":"))),
    )
