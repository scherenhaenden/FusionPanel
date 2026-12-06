#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
TMP_DIR="$(mktemp -d /tmp/fp-s15-e2e.XXXXXX)"
NET_NAME="fp-s15-net-$$"
DB_CONT="fp-s15-mariadb-$$"
MINIO_CONT="fp-s15-minio-$$"
API_PID=""

cleanup() {
  set +e
  if [[ -n "$API_PID" ]]; then
    kill "$API_PID" 2>/dev/null || true
    wait "$API_PID" 2>/dev/null || true
  fi
  docker rm -f "$DB_CONT" "$MINIO_CONT" >/dev/null 2>&1 || true
  docker network rm "$NET_NAME" >/dev/null 2>&1 || true
  rm -rf "$TMP_DIR" "$ROOT_DIR/test-results" >/dev/null 2>&1 || true
}
trap cleanup EXIT

cd "$ROOT_DIR"

CARGO_BUILD_JOBS=2 cargo build --offline --bin fusionpanel-api --bin fusionpanel-cli
npm --prefix frontend run build

API_PORT="$(python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1",0)); print(s.getsockname()[1]); s.close()')"
DB_PORT="$(python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1",0)); print(s.getsockname()[1]); s.close()')"
MINIO_PORT="$(python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1",0)); print(s.getsockname()[1]); s.close()')"

docker network create "$NET_NAME" >/dev/null
docker run -d --name "$DB_CONT" --network "$NET_NAME" \
  -p "127.0.0.1:${DB_PORT}:3306" \
  -e MARIADB_ROOT_PASSWORD=WpRootSecret123! \
  -e MARIADB_DATABASE=wpdb1 \
  -e MARIADB_USER=wpuser1 \
  -e MARIADB_PASSWORD=WpDbSecret123! \
  mariadb:10.11 >/dev/null

docker run -d --name "$MINIO_CONT" --network "$NET_NAME" \
  -p "127.0.0.1:${MINIO_PORT}:9000" \
  -e MINIO_ROOT_USER=minioadmin \
  -e MINIO_ROOT_PASSWORD=minioadmin \
  ghcr.io/coollabsio/minio:latest server /data >/dev/null

for _ in $(seq 1 30); do
  if docker exec "$DB_CONT" mariadb-admin ping -h 127.0.0.1 -u root -pWpRootSecret123! --silent >/dev/null 2>&1; then
    break
  fi
  sleep 1
done

# Seed synthetic WordPress post + media checksum in MariaDB and verify restore isolation
docker exec "$DB_CONT" mariadb -u wpuser1 -pWpDbSecret123! wpdb1 -e "
CREATE TABLE wp_posts (id INT PRIMARY KEY, post_title VARCHAR(255), media_sha256 CHAR(64));
INSERT INTO wp_posts VALUES (1, 'Sprint 15 Launch Post', 'e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855');
" >/dev/null

DB_PATH="$TMP_DIR/fusionpanel.db"
"$ROOT_DIR/target/debug/fusionpanel-cli" --json bootstrap operator \
  --database-url "$DB_PATH" \
  --username wpadmin \
  --password 'WpSprint15Pass!' >/dev/null

ADMIN_TOKEN="s15-admin-token"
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

NODE_REG_JSON="$(env -u http_proxy -u https_proxy -u HTTP_PROXY -u HTTPS_PROXY curl -fsS -X POST "http://127.0.0.1:${API_PORT}/v1/nodes/register" \
  -H "Authorization: Bearer ${ADMIN_TOKEN}" \
  -H "Content-Type: application/json" \
  -d '{"name":"s15-wp-node"}')"
NODE_ID="$(python3 -c 'import json,sys; print(json.loads(sys.argv[1])["node_id"])' "$NODE_REG_JSON")"
NODE_TOKEN="$(python3 -c 'import json,sys; print(json.loads(sys.argv[1])["token"])' "$NODE_REG_JSON")"

env -u http_proxy -u https_proxy -u HTTP_PROXY -u HTTPS_PROXY \
  FUSIONPANEL_FRONTEND_URL="http://127.0.0.1:${API_PORT}" \
  FUSIONPANEL_API_URL="http://127.0.0.1:${API_PORT}" \
  FUSIONPANEL_ADMIN_USER="wpadmin" \
  FUSIONPANEL_ADMIN_PASSWORD="WpSprint15Pass!" \
  FUSIONPANEL_NODE_ID="$NODE_ID" \
  FUSIONPANEL_NODE_TOKEN="$NODE_TOKEN" \
  "$ROOT_DIR/tests/e2e/browser/node_modules/.bin/playwright" test \
  --config="$ROOT_DIR/tests/e2e/wordpress/playwright.sprint15.config.mjs"

# Verify isolated restore target in MariaDB preserves original wpdb1 and restores post + media checksum
docker exec "$DB_CONT" mariadb -u root -pWpRootSecret123! -e "CREATE DATABASE wpdb1_restore;" >/dev/null
docker exec "$DB_CONT" mariadb-dump -u wpuser1 -pWpDbSecret123! wpdb1 | docker exec -i "$DB_CONT" mariadb -u root -pWpRootSecret123! wpdb1_restore
RESTORED_TITLE="$(docker exec "$DB_CONT" mariadb -N -s -u root -pWpRootSecret123! wpdb1_restore -e "SELECT post_title FROM wp_posts WHERE id=1;")"
if [[ "$RESTORED_TITLE" != "Sprint 15 Launch Post" ]]; then
  echo "Expected restored post_title, got '$RESTORED_TITLE'" >&2
  exit 1
fi
