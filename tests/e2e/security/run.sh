#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
TMP_DIR="$(mktemp -d /tmp/fp-s18-e2e.XXXXXX)"
API_PID=""

cleanup() {
  set +e
  if [[ -n "$API_PID" ]]; then
    kill "$API_PID" 2>/dev/null || true
    wait "$API_PID" 2>/dev/null || true
  fi
  rm -rf "$TMP_DIR" "$ROOT_DIR/test-results" >/dev/null 2>&1 || true
}
trap cleanup EXIT

cd "$ROOT_DIR"

CARGO_BUILD_JOBS=2 cargo build --offline --bin fusionpanel-api --bin fusionpanel-cli
npm --prefix frontend run build

API_PORT="$(python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1",0)); print(s.getsockname()[1]); s.close()')"
DB_PATH="$TMP_DIR/fusionpanel.db"

"$ROOT_DIR/target/debug/fusionpanel-cli" --json bootstrap operator \
  --database-url "$DB_PATH" \
  --username secadmin \
  --password 'S18SecPass!' >/dev/null

ADMIN_TOKEN="s18-admin-token"
env -u http_proxy -u https_proxy -u HTTP_PROXY -u HTTPS_PROXY \
  FUSIONPANEL_DATABASE_URL="$DB_PATH" \
  FUSIONPANEL_LISTEN="127.0.0.1:${API_PORT}" \
  FUSIONPANEL_FRONTEND_DIR="$ROOT_DIR/frontend/dist" \
  FUSIONPANEL_ADMIN_TOKEN="$ADMIN_TOKEN" \
  FUSIONPANEL_COOKIE_SECURE="false" \
  "$ROOT_DIR/target/debug/fusionpanel-api" >"$TMP_DIR/api.log" 2>&1 &
API_PID=$!

for _ in $(seq 1 30); do
  if env -u http_proxy -u https_proxy -u HTTP_PROXY -u HTTPS_PROXY curl -fsS "http://127.0.0.1:${API_PORT}/v1/health" >/dev/null 2>&1; then
    break
  fi
  sleep 0.5
done

REG_NODE="$(env -u http_proxy -u https_proxy -u HTTP_PROXY -u HTTPS_PROXY curl -fsS -X POST "http://127.0.0.1:${API_PORT}/v1/nodes/register" \
  -H "Authorization: Bearer ${ADMIN_TOKEN}" \
  -H "Content-Type: application/json" \
  -d '{"name":"sec-node-s18","scope":"security"}')"
SEC_NODE_ID="$(python3 -c 'import json,sys; print(json.loads(sys.argv[1])["node_id"])' "$REG_NODE")"

env -u http_proxy -u https_proxy -u HTTP_PROXY -u HTTPS_PROXY \
  FUSIONPANEL_FRONTEND_URL="http://127.0.0.1:${API_PORT}" \
  FUSIONPANEL_API_URL="http://127.0.0.1:${API_PORT}" \
  FUSIONPANEL_ADMIN_USER="secadmin" \
  FUSIONPANEL_ADMIN_PASSWORD="S18SecPass!" \
  FUSIONPANEL_SEC_NODE_ID="$SEC_NODE_ID" \
  "$ROOT_DIR/tests/e2e/browser/node_modules/.bin/playwright" test \
  --config="$ROOT_DIR/tests/e2e/security/playwright.sprint18.config.mjs"
