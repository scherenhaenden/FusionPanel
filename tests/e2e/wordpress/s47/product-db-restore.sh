#!/usr/bin/env bash
# Exercise the product rollback against a separate, initially empty schema.
set -euo pipefail
test "${GITHUB_ACTIONS:-}" = true
test "${RUNNER_ENVIRONMENT:-}" = github-hosted
test "$(id -u)" != 0
test -n "${FP_S47_DB_CONTAINER:-}"
test -n "${FP_S47_DB_HOST:-}"
[[ "${GITHUB_RUN_ID:-}" =~ ^[0-9]+$ && "${GITHUB_RUN_ATTEMPT:-}" =~ ^[0-9]+$ ]]
root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../../../.." && pwd)
suffix="${GITHUB_RUN_ID}${GITHUB_RUN_ATTEMPT}"
target="fp47dst${suffix}"
user="fp47r${GITHUB_RUN_ID: -8}"
scratch=$(mktemp -d "${RUNNER_TEMP:?}/fp47-product-${suffix}-XXXXXX")
chmod 700 "$scratch"
export FP_S47_ROOT_PASSWORD=FixtureRootPass123! FP_S47_TARGET_PASSWORD=FixtureRestorePass123!
created_db=false
created_user=false
sql() {
  MYSQL_PWD="$FP_S47_ROOT_PASSWORD" docker exec -e MYSQL_PWD "$FP_S47_DB_CONTAINER" \
    mariadb --batch --skip-column-names -u root -e "$1"
}
cleanup() {
  set +e
  if $created_user; then sql "DROP USER IF EXISTS '${user}'@'%'" >/dev/null; fi
  if $created_db; then sql "DROP DATABASE IF EXISTS ${target}" >/dev/null; fi
  if [[ "$scratch" = "${RUNNER_TEMP}/fp47-product-${suffix}-"* && ! -L "$scratch" ]]; then rm -rf -- "$scratch"; fi
}
trap cleanup EXIT
sql "CREATE DATABASE ${target} CHARACTER SET utf8mb4"
created_db=true
sql "CREATE USER '${user}'@'%' IDENTIFIED BY '${FP_S47_TARGET_PASSWORD}'"
created_user=true
sql "GRANT ALL ON \`${target}\`.* TO '${user}'@'%'"
export FP_S47_TARGET="$target" FP_S47_TARGET_USER="$user" FP_S47_CLIENT_DIR="$root/tests/e2e/wordpress/s47/clients"
export FUSIONPANEL_WORDPRESS_DB_RESTORE_CONFIG="$scratch/config.json"
python3 - <<'PY'
import json, os
config = {"host": os.environ["FP_S47_DB_HOST"], "port": 3306,
          "source_database": "wpdb", "source_user": "wpuser",
          "target_database": os.environ["FP_S47_TARGET"],
          "target_user": os.environ["FP_S47_TARGET_USER"],
          "target_password": os.environ["FP_S47_TARGET_PASSWORD"],
          "client_dir": os.environ["FP_S47_CLIENT_DIR"]}
fd = os.open(os.environ["FUSIONPANEL_WORDPRESS_DB_RESTORE_CONFIG"], os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
with os.fdopen(fd, "w") as file:
    json.dump(config, file)
PY
test "$(sql "SELECT COUNT(*) FROM information_schema.TABLES WHERE TABLE_SCHEMA='${target}'")" = 0
cd "$root"
cargo test --locked --manifest-path crates/agent/Cargo.toml --test wordpress_live -- --ignored --exact real_wordpress_failed_update_restores_content
test "$(sql "SELECT post_content FROM wpdb.wp_posts WHERE post_title='Preserved S47 content'")" = after-update
test "$(sql "SELECT post_content FROM ${target}.wp_posts WHERE post_title='Preserved S47 content'")" = fixture-data
cargo test --locked --manifest-path crates/agent/Cargo.toml --lib wordpress_database::tests -- --include-ignored --test-threads=1
echo "PASS product rollback restored snapshot to empty independent schema; source change preserved; nonempty target rejected"
