#!/usr/bin/env bash
set -euo pipefail
test "${RUNNER_ENVIRONMENT:-}" = github-hosted
test "$(id -u)" != 0
root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../../../.." && pwd)
suffix="${GITHUB_RUN_ID}-${GITHUB_RUN_ATTEMPT}"
db="fp-s47-db-${suffix}"
image="fp-s47-wordpress-${suffix}"
cleanup() {
  docker rm -f "$db" >/dev/null 2>&1 || true
  docker image rm "$image" >/dev/null 2>&1 || true
}
trap cleanup EXIT
docker pull wordpress:php8.3-apache
docker pull busybox:1.36
docker pull mariadb:10.11
base=$(docker image inspect --format '{{index .RepoDigests 0}}' wordpress:php8.3-apache)
docker build --build-arg "WORDPRESS_BASE=$base" --build-arg "RUNTIME_GID=$(id -g)" --build-arg "RUNTIME_UID=$(id -u)" -t "$image" "$root/tests/e2e/wordpress/s47"
docker run -d --name "$db" --network bridge \
  -e MARIADB_ROOT_PASSWORD=FixtureRootPass123! -e MARIADB_DATABASE=wpdb \
  -e MARIADB_USER=wpuser -e MARIADB_PASSWORD=FixtureDatabasePass123! mariadb:10.11 >/dev/null
ready=false
for _ in $(seq 1 60); do
  if docker exec "$db" mariadb-admin ping -h 127.0.0.1 -u root -pFixtureRootPass123! --silent >/dev/null 2>&1; then ready=true; break; fi
  sleep 1
done
test "$ready" = true
export FP_S47_DB_CONTAINER="$db"
export FP_S47_DB_HOST=$(docker inspect --format '{{range .NetworkSettings.Networks}}{{.IPAddress}}{{end}}' "$db")
export FP_S47_WORDPRESS_IMAGE="$image" FP_S47_BROKEN_IMAGE=busybox:1.36
export FP_S47_WORDPRESS_VERSION=$(docker run --rm --entrypoint php "$image" -r 'include "/usr/src/wordpress/wp-includes/version.php"; echo $wp_version;')
export FUSIONPANEL_WORDPRESS_RUNTIME_GID=$(id -g)
cd "$root"
cargo test --locked --manifest-path crates/agent/Cargo.toml --test wordpress_live -- --ignored --exact real_wordpress_failed_update_restores_content

timeout 10m bash tests/e2e/wordpress/s47/database-restore.sh
