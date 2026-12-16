#!/usr/bin/python3
"""Real signed heartbeat fixture for the standalone node acceptance gates."""
import os
import sys

sys.dont_write_bytecode = True
from nodes_http import main

scenario = os.environ.get("FUSIONPANEL_NODES_TEST_SCENARIO")
binary = os.environ.get("FUSIONPANEL_NODES_API_BINARY")
if scenario not in ("two-identities-signed-transport", "enroll-two-revoke-one-reject-requests") or not binary:
    raise SystemExit("BLOCKED: missing or invalid scenario or API binary")
main(binary, signed=True)
print(f"RESULT=PASS;scenario={scenario}")
