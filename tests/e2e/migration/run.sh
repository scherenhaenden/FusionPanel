#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
TMP_DIR="$(mktemp -d /tmp/fp-s19-e2e.XXXXXX)"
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

mkdir -p "$TMP_DIR/export_src"
printf '<!doctype html><h1>CloudPanel Static Export</h1>\n' >"$TMP_DIR/export_src/index.html"
printf 'CREATE TABLE items (id INT PRIMARY KEY);\n' >"$TMP_DIR/export_src/dump.sql"
EXPORT_ARCHIVE="$TMP_DIR/cloudpanel-export.tar.gz"
tar -czf "$EXPORT_ARCHIVE" -C "$TMP_DIR/export_src" .
EXPORT_SHA256="$(sha256sum "$EXPORT_ARCHIVE" | awk '{print $1}')"

API_PORT="$(python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1",0)); print(s.getsockname()[1]); s.close()')"
DB_PATH="$TMP_DIR/fusionpanel.db"

"$ROOT_DIR/target/debug/fusionpanel-cli" --json bootstrap operator \
  --database-url "$DB_PATH" \
  --username migadmin \
  --password 'S19MigPass!' >/dev/null

ADMIN_TOKEN="s19-admin-token"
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
  -d '{"name":"mig-node-s19","scope":"migration"}')"
MIG_NODE_ID="$(python3 -c 'import json,sys; print(json.loads(sys.argv[1])["node_id"])' "$REG_NODE")"
MIG_NODE_TOKEN="$(python3 -c 'import json,sys; print(json.loads(sys.argv[1])["token"])' "$REG_NODE")"

env -u http_proxy -u https_proxy -u HTTP_PROXY -u HTTPS_PROXY \
  FUSIONPANEL_FRONTEND_URL="http://127.0.0.1:${API_PORT}" \
  FUSIONPANEL_API_URL="http://127.0.0.1:${API_PORT}" \
  FUSIONPANEL_ADMIN_USER="migadmin" \
  FUSIONPANEL_ADMIN_PASSWORD="S19MigPass!" \
  FUSIONPANEL_MIG_NODE_ID="$MIG_NODE_ID" \
  FUSIONPANEL_MIG_NODE_TOKEN="$MIG_NODE_TOKEN" \
  FUSIONPANEL_EXPORT_ARCHIVE="$EXPORT_ARCHIVE" \
  FUSIONPANEL_EXPORT_SHA256="$EXPORT_SHA256" \
  "$ROOT_DIR/tests/e2e/browser/node_modules/.bin/playwright" test \
  --config="$ROOT_DIR/tests/e2e/migration/playwright.sprint19.config.mjs"
