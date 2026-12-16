#!/usr/bin/env bash
# Real MariaDB/WordPress reference fixture. This does not invoke a product restore API.
set -euo pipefail
test "${RUNNER_ENVIRONMENT:-}" = github-hosted
test "${GITHUB_ACTIONS:-}" = true
test "$(id -u)" != 0
test -n "${FP_S47_DB_CONTAINER:-}"
test -n "${FP_S47_WORDPRESS_IMAGE:-}"
[[ "${GITHUB_RUN_ID:-}" =~ ^[0-9]+$ && "${GITHUB_RUN_ATTEMPT:-}" =~ ^[0-9]+$ ]]
suffix="${GITHUB_RUN_ID}_${GITHUB_RUN_ATTEMPT}"
src="fp47_src_${suffix}"
dst="fp47_dst_${suffix}"
source_container="fp47-source-${suffix}"
target_container="fp47-target-${suffix}"
scratch=$(mktemp -d "${RUNNER_TEMP:?}/fp47-restore-${suffix}-XXXXXX")
chmod 700 "$scratch"
export MYSQL_PWD=FixtureRootPass123!
export WORDPRESS_DB_USER=wpuser WORDPRESS_DB_PASSWORD=FixtureDatabasePass123!
export WORDPRESS_DB_HOST="${FP_S47_DB_HOST:?}:3306"
created_src=false
created_dst=false
cleanup() {
  set +e
  for container in "$source_container" "$target_container"; do
    owner=$(docker inspect -f '{{ index .Config.Labels "fp.s47.restore" }}' "$container" 2>/dev/null)
    if [[ "$owner" = "$suffix" ]]; then docker rm -f -v "$container" >/dev/null; fi
  done
  if $created_src; then docker exec -e MYSQL_PWD "$FP_S47_DB_CONTAINER" mariadb -u root -e "DROP DATABASE IF EXISTS $src" >/dev/null; fi
  if $created_dst; then docker exec -e MYSQL_PWD "$FP_S47_DB_CONTAINER" mariadb -u root -e "DROP DATABASE IF EXISTS $dst" >/dev/null; fi
  if [[ "$scratch" = "${RUNNER_TEMP}/fp47-restore-${suffix}-"* && ! -L "$scratch" ]]; then rm -rf -- "$scratch"; fi
}
trap cleanup EXIT
sql() {
  docker exec -e MYSQL_PWD "$FP_S47_DB_CONTAINER" mariadb --batch --skip-column-names -u root -e "$1"
}
# The names are run-scoped and creation must succeed without reusing an existing database.
sql "CREATE DATABASE $src CHARACTER SET utf8mb4"
created_src=true
sql "CREATE DATABASE $dst CHARACTER SET utf8mb4"
created_dst=true
sql "GRANT ALL ON $src.* TO 'wpuser'@'%'; GRANT ALL ON $dst.* TO 'wpuser'@'%';"
start_wp() {
  local name=$1 database=$2
  export WORDPRESS_DB_NAME="$database"
  docker run -d --name "$name" --label "fp.s47.restore=$suffix" --security-opt=no-new-privileges \
    --memory=768m --cpus=1 -p 127.0.0.1::80 -e WORDPRESS_DB_HOST -e WORDPRESS_DB_USER \
    -e WORDPRESS_DB_PASSWORD -e WORDPRESS_DB_NAME -e FP_FIXTURE_UID -e FP_FIXTURE_GID \
    "${FP_S47_WORDPRESS_IMAGE}" >/dev/null
}
export FP_FIXTURE_UID="$(id -u)" FP_FIXTURE_GID="$(id -g)"
port_for() {
  local port
  port=$(docker port "$1" 80/tcp | awk -F: '{print $NF}')
  [[ "$port" =~ ^[0-9]+$ ]]
  printf '%s' "$port"
}
wait_php() {
  for _ in $(seq 1 60); do
    if docker exec "$1" test -f /var/www/html/wp-config.php >/dev/null 2>&1; then return; fi
    sleep 1
  done
  return 1
}
start_wp "$source_container" "$src"
wait_php "$source_container"
export FP_S47_SITE_URL="http://127.0.0.1:$(port_for "$source_container")"
export FP_S47_ADMIN_PASSWORD=FixtureAdminPass123!
docker exec -e FP_S47_SITE_URL -e FP_S47_ADMIN_PASSWORD "$source_container" php -r '
define("WP_INSTALLING", true);
require "/var/www/html/wp-load.php";
require "/var/www/html/wp-admin/includes/upgrade.php";
if (!is_blog_installed()) wp_install("S47", "fixtureadmin", "fixture@example.test", true, "", getenv("FP_S47_ADMIN_PASSWORD"));
update_option("home", getenv("FP_S47_SITE_URL"));
update_option("siteurl", getenv("FP_S47_SITE_URL"));
$id = wp_insert_post(["post_title"=>"Snapshot content", "post_name"=>"s47-snapshot", "post_content"=>"before-update", "post_status"=>"publish"]);
if (!$id || is_wp_error($id)) exit(1);
'
# Require transactional tables for a consistent data snapshot.
test "$(sql "SELECT COUNT(*) FROM information_schema.TABLES WHERE TABLE_SCHEMA='$src' AND TABLE_TYPE='BASE TABLE' AND (ENGINE IS NULL OR ENGINE <> 'InnoDB')")" = 0
umask 077
docker exec -e MYSQL_PWD "$FP_S47_DB_CONTAINER" mariadb-dump -u root --single-transaction \
  --skip-lock-tables --skip-add-locks --skip-add-drop-table --hex-blob "$src" > "$scratch/database.sql"
test -s "$scratch/database.sql"
sha256sum "$scratch/database.sql" > "$scratch/database.sha256"
# Change the source after the snapshot, so the restored content proves snapshot timing.
docker exec "$source_container" php -r '
require "/var/www/html/wp-load.php";
$p = get_posts(["name"=>"s47-snapshot", "post_type"=>"post", "post_status"=>"publish"]);
if (count($p) !== 1 || is_wp_error(wp_update_post(["ID"=>$p[0]->ID, "post_content"=>"after-update"]))) exit(1);
'
test "$(sql "SELECT COUNT(*) FROM information_schema.TABLES WHERE TABLE_SCHEMA='$dst'")" = 0
sha256sum --check --status "$scratch/database.sha256"
docker exec -i -e MYSQL_PWD "$FP_S47_DB_CONTAINER" mariadb --binary-mode -u root "$dst" < "$scratch/database.sql"
start_wp "$target_container" "$dst"
wait_php "$target_container"
export FP_S47_SITE_URL="http://127.0.0.1:$(port_for "$target_container")"
# Update the two canonical URL options through WordPress, without rewriting serialized content.
docker exec -e FP_S47_SITE_URL "$target_container" php -r '
require "/var/www/html/wp-load.php";
$p = get_posts(["name"=>"s47-snapshot", "post_type"=>"post", "post_status"=>"publish"]);
if (count($p) !== 1 || $p[0]->post_content !== "before-update") exit(1);
update_option("home", getenv("FP_S47_SITE_URL"));
update_option("siteurl", getenv("FP_S47_SITE_URL"));
'
docker exec "$source_container" php -r '
require "/var/www/html/wp-load.php";
$p = get_posts(["name"=>"s47-snapshot", "post_type"=>"post", "post_status"=>"publish"]);
if (count($p) !== 1 || $p[0]->post_content !== "after-update") exit(1);
'
curl -fsS --max-time 10 "$FP_S47_SITE_URL/" >/dev/null
echo "PASS reference WordPress/MariaDB snapshot, isolated restore, source preservation and served target"
