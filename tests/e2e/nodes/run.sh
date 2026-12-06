#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
TMP_DIR="$(mktemp -d /tmp/fp-s17-e2e.XXXXXX)"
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
  --username nodeadmin \
  --password 'S17NodePass!' >/dev/null

ADMIN_TOKEN="s17-admin-token"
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

REG_A="$(env -u http_proxy -u https_proxy -u HTTP_PROXY -u HTTPS_PROXY curl -fsS -X POST "http://127.0.0.1:${API_PORT}/v1/nodes/register" \
  -H "Authorization: Bearer ${ADMIN_TOKEN}" \
  -H "Content-Type: application/json" \
  -d '{"name":"node-alpha","scope":"web"}')"
NODE_A_ID="$(python3 -c 'import json,sys; print(json.loads(sys.argv[1])["node_id"])' "$REG_A")"
NODE_A_TOKEN="$(python3 -c 'import json,sys; print(json.loads(sys.argv[1])["token"])' "$REG_A")"

REG_B="$(env -u http_proxy -u https_proxy -u HTTP_PROXY -u HTTPS_PROXY curl -fsS -X POST "http://127.0.0.1:${API_PORT}/v1/nodes/register" \
  -H "Authorization: Bearer ${ADMIN_TOKEN}" \
  -H "Content-Type: application/json" \
  -d '{"name":"node-beta","scope":"data"}')"
NODE_B_ID="$(python3 -c 'import json,sys; print(json.loads(sys.argv[1])["node_id"])' "$REG_B")"
NODE_B_TOKEN="$(python3 -c 'import json,sys; print(json.loads(sys.argv[1])["token"])' "$REG_B")"

env -u http_proxy -u https_proxy -u HTTP_PROXY -u HTTPS_PROXY \
  FUSIONPANEL_FRONTEND_URL="http://127.0.0.1:${API_PORT}" \
  FUSIONPANEL_API_URL="http://127.0.0.1:${API_PORT}" \
  FUSIONPANEL_ADMIN_USER="nodeadmin" \
  FUSIONPANEL_ADMIN_PASSWORD="S17NodePass!" \
  FUSIONPANEL_NODE_A_ID="$NODE_A_ID" \
  FUSIONPANEL_NODE_A_TOKEN="$NODE_A_TOKEN" \
  FUSIONPANEL_NODE_B_ID="$NODE_B_ID" \
  FUSIONPANEL_NODE_B_TOKEN="$NODE_B_TOKEN" \
  "$ROOT_DIR/tests/e2e/browser/node_modules/.bin/playwright" test \
  --config="$ROOT_DIR/tests/e2e/nodes/playwright.sprint17.config.mjs"
