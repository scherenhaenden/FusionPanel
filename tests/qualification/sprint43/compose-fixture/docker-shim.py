#!/usr/bin/python3
"""Forward fixed Compose requests to the hosted fixture's restricted broker."""
import json
import sys
import urllib.error
import urllib.request

with open("/opt/fp-s43/broker.json", encoding="utf-8") as file:
    config = json.load(file)
request = urllib.request.Request(
    config["url"],
    data=json.dumps(sys.argv[1:]).encode(),
    headers={"Authorization": "Bearer " + config["token"], "Content-Type": "application/json"},
    method="POST",
)
try:
    with urllib.request.urlopen(request, timeout=175) as response:
        output = response.read(1048577)
    if len(output) > 1048576:
        raise SystemExit(1)
    sys.stdout.buffer.write(output)
except (OSError, urllib.error.URLError):
    raise SystemExit(1)
