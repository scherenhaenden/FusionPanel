#!/usr/bin/env bash
set -euo pipefail
test "${RUNNER_ENVIRONMENT:-}" = github-hosted
test "$(id -u)" != 0
root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../../../.." && pwd)
suffix="${GITHUB_RUN_ID}-${GITHUB_RUN_ATTEMPT}"
db="fp-s47-db-${suffix}"
image="fp-s47-wordpress-${suffix}"
cleanup() {
  local owner container
  for container in $(docker ps -aq --filter "label=fp.s47.wp-runtime=$suffix"); do
    owner=$(docker inspect -f '{{ index .Config.Labels "fp.s47.wp-runtime" }}' "$container" 2>/dev/null || true)
    if [[ "$owner" = "$suffix" ]]; then docker rm -f -v "$container" >/dev/null; fi
  done
  owner=$(docker inspect -f '{{ index .Config.Labels "fp.s47.wp" }}' "$db" 2>/dev/null || true)
  if [[ "$owner" = "$suffix" ]]; then docker rm -f -v "$db" >/dev/null; fi
  owner=$(docker image inspect -f '{{ index .Config.Labels "fp.s47.wp" }}' "$image" 2>/dev/null || true)
  if [[ "$owner" = "$suffix" ]]; then docker image rm "$image" >/dev/null; fi
}
trap cleanup EXIT
docker pull wordpress:php8.3-apache
docker pull busybox:1.36
docker pull mariadb:10.11
base=$(docker image inspect --format '{{index .RepoDigests 0}}' wordpress:php8.3-apache)
docker build --label "fp.s47.wp=$suffix" --build-arg "WORDPRESS_BASE=$base" --build-arg "RUNTIME_GID=$(id -g)" --build-arg "RUNTIME_UID=$(id -u)" -t "$image" "$root/tests/e2e/wordpress/s47"
docker run -d --name "$db" --label "fp.s47.wp=$suffix" --network bridge --memory=1g --cpus=1 --security-opt=no-new-privileges \
  -e MARIADB_ROOT_PASSWORD=FixtureRootPass123! -e MARIADB_DATABASE=wpdb \
  -e MARIADB_USER=wpuser -e MARIADB_PASSWORD=FixtureDatabasePass123! mariadb:10.11 >/dev/null
ready=false
for _ in $(seq 1 60); do
  if MYSQL_PWD=FixtureRootPass123! docker exec -e MYSQL_PWD "$db" mariadb-admin ping -h 127.0.0.1 -u root --silent >/dev/null 2>&1; then ready=true; break; fi
  sleep 1
done
test "$ready" = true
export FP_S47_DB_CONTAINER="$db"
export FP_S47_DB_HOST=$(docker inspect --format '{{range .NetworkSettings.Networks}}{{.IPAddress}}{{end}}' "$db")
export FP_S47_WORDPRESS_IMAGE="$image" FP_S47_BROKEN_IMAGE=busybox:1.36
export FP_S47_WORDPRESS_VERSION=$(docker run --rm --entrypoint php "$image" -r 'include "/usr/src/wordpress/wp-includes/version.php"; echo $wp_version;')
export FUSIONPANEL_WORDPRESS_RUNTIME_GID=$(id -g)
cd "$root"
timeout 12m bash tests/e2e/wordpress/s47/product-db-restore.sh
