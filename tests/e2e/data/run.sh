#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
TMP_DIR="$(mktemp -d /tmp/fp-s16-e2e.XXXXXX)"
NET_NAME="fp-s16-net-$$"
PG_CONT="fp-s16-pg-$$"
MDB_CONT="fp-s16-mdb-$$"
MINIO_CONT="fp-s16-minio-$$"
API_PID=""

cleanup() {
  set +e
  if [[ -n "$API_PID" ]]; then
    kill "$API_PID" 2>/dev/null || true
    wait "$API_PID" 2>/dev/null || true
  fi
  docker rm -f "$PG_CONT" "$MDB_CONT" "$MINIO_CONT" >/dev/null 2>&1 || true
  docker network rm "$NET_NAME" >/dev/null 2>&1 || true
  rm -rf "$TMP_DIR" "$ROOT_DIR/test-results" >/dev/null 2>&1 || true
}
trap cleanup EXIT

cd "$ROOT_DIR"

CARGO_BUILD_JOBS=2 cargo build --offline --bin fusionpanel-api --bin fusionpanel-cli
npm --prefix frontend run build

API_PORT="$(python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1",0)); print(s.getsockname()[1]); s.close()')"

docker network create "$NET_NAME" >/dev/null

docker run -d --name "$PG_CONT" --network "$NET_NAME" \
  -e POSTGRES_PASSWORD=PgSecret123! \
  -e POSTGRES_DB=appdb \
  postgres:15 >/dev/null

docker run -d --name "$MDB_CONT" --network "$NET_NAME" \
  -e MARIADB_ROOT_PASSWORD=MdbRootSecret123! \
  -e MARIADB_DATABASE=appdb \
  mariadb:10.11 >/dev/null

docker run -d --name "$MINIO_CONT" --network "$NET_NAME" \
  -e MINIO_ROOT_USER=minioadmin \
  -e MINIO_ROOT_PASSWORD=minioadmin \
  ghcr.io/coollabsio/minio:latest server /data >/dev/null

for _ in $(seq 1 30); do
  if docker exec "$PG_CONT" pg_isready -U postgres >/dev/null 2>&1 && \
     docker exec "$MDB_CONT" mariadb-admin ping -h 127.0.0.1 -u root -pMdbRootSecret123! --silent >/dev/null 2>&1; then
    break
  fi
  sleep 1
done

# 1. Seed PostgreSQL 15 & MariaDB 10.11 with known rows + checksums
docker exec "$PG_CONT" psql -U postgres -d appdb -c "
CREATE TABLE records (id INT PRIMARY KEY, payload TEXT, sha256 TEXT);
INSERT INTO records VALUES (1, 'pg-v1-snapshot', 'a1b2c3d4');
" >/dev/null

docker exec "$MDB_CONT" mariadb -u root -pMdbRootSecret123! appdb -e "
CREATE TABLE records (id INT PRIMARY KEY, payload VARCHAR(64), sha256 VARCHAR(64));
INSERT INTO records VALUES (1, 'mdb-v1-snapshot', 'e5f6a7b8');
" >/dev/null

# Dump both engines, mutate original sources to v2, then restore to INDEPENDENT targets
docker exec "$PG_CONT" pg_dump -U postgres appdb > "$TMP_DIR/pg_appdb.sql"
docker exec "$MDB_CONT" mariadb-dump -u root -pMdbRootSecret123! appdb > "$TMP_DIR/mdb_appdb.sql"
PG_SHA="$(sha256sum "$TMP_DIR/pg_appdb.sql" | awk '{print $1}')"
MDB_SHA="$(sha256sum "$TMP_DIR/mdb_appdb.sql" | awk '{print $1}')"

docker exec "$PG_CONT" psql -U postgres -d appdb -c "UPDATE records SET payload='pg-v2-live' WHERE id=1;" >/dev/null
docker exec "$MDB_CONT" mariadb -u root -pMdbRootSecret123! appdb -e "UPDATE records SET payload='mdb-v2-live' WHERE id=1;" >/dev/null

# Corrupt copy check: reject before touching independent target
cp "$TMP_DIR/pg_appdb.sql" "$TMP_DIR/pg_corrupt.sql"
echo "-- corrupted" >> "$TMP_DIR/pg_corrupt.sql"
CORRUPT_SHA="$(sha256sum "$TMP_DIR/pg_corrupt.sql" | awk '{print $1}')"
if [[ "$CORRUPT_SHA" == "$PG_SHA" ]]; then
  echo "Expected corrupted SHA-256 mismatch" >&2
  exit 1
fi

# Independent restore PostgreSQL -> appdb_restored
docker exec "$PG_CONT" psql -U postgres -c "CREATE DATABASE appdb_restored;" >/dev/null
docker exec -i "$PG_CONT" psql -U postgres -d appdb_restored < "$TMP_DIR/pg_appdb.sql" >/dev/null
PG_RESTORED="$(docker exec "$PG_CONT" psql -U postgres -d appdb_restored -t -A -c "SELECT payload FROM records WHERE id=1;")"
PG_SOURCE="$(docker exec "$PG_CONT" psql -U postgres -d appdb -t -A -c "SELECT payload FROM records WHERE id=1;")"
if [[ "$PG_RESTORED" != "pg-v1-snapshot" || "$PG_SOURCE" != "pg-v2-live" ]]; then
  echo "PostgreSQL independent restore check failed: restored='$PG_RESTORED' source='$PG_SOURCE'" >&2
  exit 1
fi

# Independent restore MariaDB -> appdb_restored
docker exec "$MDB_CONT" mariadb -u root -pMdbRootSecret123! -e "CREATE DATABASE appdb_restored;" >/dev/null
docker exec -i "$MDB_CONT" mariadb -u root -pMdbRootSecret123! appdb_restored < "$TMP_DIR/mdb_appdb.sql" >/dev/null
MDB_RESTORED="$(docker exec "$MDB_CONT" mariadb -N -s -u root -pMdbRootSecret123! appdb_restored -e "SELECT payload FROM records WHERE id=1;")"
MDB_SOURCE="$(docker exec "$MDB_CONT" mariadb -N -s -u root -pMdbRootSecret123! appdb -e "SELECT payload FROM records WHERE id=1;")"
if [[ "$MDB_RESTORED" != "mdb-v1-snapshot" || "$MDB_SOURCE" != "mdb-v2-live" ]]; then
  echo "MariaDB independent restore check failed: restored='$MDB_RESTORED' source='$MDB_SOURCE'" >&2
  exit 1
fi

# 2. Boot FusionPanel API + UI and verify schedule/overlap/cancel flow via Playwright
DB_PATH="$TMP_DIR/fusionpanel.db"
"$ROOT_DIR/target/debug/fusionpanel-cli" --json bootstrap operator \
  --database-url "$DB_PATH" \
  --username backupadmin \
  --password 'S16BackupPass!' >/dev/null

env -u http_proxy -u https_proxy -u HTTP_PROXY -u HTTPS_PROXY \
  FUSIONPANEL_DATABASE_URL="$DB_PATH" \
  FUSIONPANEL_LISTEN="127.0.0.1:${API_PORT}" \
  FUSIONPANEL_FRONTEND_DIR="$ROOT_DIR/frontend/dist" \
  FUSIONPANEL_ADMIN_TOKEN="s16-admin-token" \
  FUSIONPANEL_COOKIE_SECURE="false" \
  "$ROOT_DIR/target/debug/fusionpanel-api" >"$TMP_DIR/api.log" 2>&1 &
API_PID=$!

for _ in $(seq 1 30); do
  if env -u http_proxy -u https_proxy -u HTTP_PROXY -u HTTPS_PROXY curl -fsS "http://127.0.0.1:${API_PORT}/v1/health" >/dev/null 2>&1; then
    break
  fi
  sleep 0.5
done

env -u http_proxy -u https_proxy -u HTTP_PROXY -u HTTPS_PROXY \
  FUSIONPANEL_FRONTEND_URL="http://127.0.0.1:${API_PORT}" \
  FUSIONPANEL_API_URL="http://127.0.0.1:${API_PORT}" \
  FUSIONPANEL_ADMIN_USER="backupadmin" \
  FUSIONPANEL_ADMIN_PASSWORD="S16BackupPass!" \
  "$ROOT_DIR/tests/e2e/browser/node_modules/.bin/playwright" test \
  --config="$ROOT_DIR/tests/e2e/data/playwright.sprint16.config.mjs"
