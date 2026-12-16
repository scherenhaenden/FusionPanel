#!/usr/bin/env bash
set -euo pipefail

[[ ${GITHUB_ACTIONS:-} == true && ${RUNNER_ENVIRONMENT:-} == github-hosted && $(id -u) != 0 ]] || {
  echo 'Requires an unprivileged GitHub-hosted runner' >&2
  exit 1
}
: "${RUNNER_TEMP:?}" "${GITHUB_RUN_ID:?}" "${GITHUB_RUN_ATTEMPT:?}"
docker_root=$(docker info --format '{{.DockerRootDir}}')
test -n "$docker_root"
df -h / /tmp "$RUNNER_TEMP" "$docker_root"
for location in / /tmp "$RUNNER_TEMP" "$docker_root"; do
  available=$(df -Pk "$location" | awk 'NR==2 {print $4}')
  test "$available" -ge 10485760 || { echo "Insufficient space on $location" >&2; exit 1; }
done
docker system df
git rev-parse HEAD
uname -a
docker version --format 'Docker server {{.Server.Version}}'

scratch=$(mktemp -d "$RUNNER_TEMP/fp-s42-uid.XXXXXXXX")
label="fp.s42.uid-run=${GITHUB_RUN_ID}-${GITHUB_RUN_ATTEMPT}"
prefix="fp-s42-uid-${GITHUB_RUN_ID}-${GITHUB_RUN_ATTEMPT}"
image=php:8.3.15-fpm-bookworm
image_id=
new_image=0
tools=$(realpath tests/e2e/s42-php-uid)
mkdir -m 755 "$scratch/config"
mkdir -m 1777 "$scratch/sites"

common=(--network none --read-only --cap-drop ALL --security-opt no-new-privileges
  --pids-limit 32 --memory 128m --cpus 0.5 --shm-size 8m
  --tmpfs /tmp:rw,noexec,nosuid,size=16m --label "$label"
  --mount "type=bind,src=$scratch/sites,dst=/fixture/sites"
  --mount "type=bind,src=$scratch/config,dst=/fixture/config,readonly"
  --mount "type=bind,src=$tools,dst=/fixture-tools,readonly")

cleanup() {
  result=$?
  trap - EXIT
  set +e
  ids=$(docker ps -aq --filter "label=$label") || result=1
  if [[ -n "$ids" ]]; then
    for id in $ids; do
      if [[ $result != 0 ]]; then docker logs --tail 30 "$id" 2>&1; fi
      docker rm -f "$id" >/dev/null || result=1
    done
  fi
  if [[ -n "$image_id" ]]; then
    for uid in 1001 1002; do
      docker run --rm "${common[@]}" --user "$uid:$uid" --entrypoint php "$image_id" \
        -n /fixture-tools/cleanup.php "$uid" || result=1
    done
    if [[ $new_image == 1 ]]; then
      current=$(docker image inspect --format '{{.Id}}' "$image" 2>/dev/null)
      if [[ $current == "$image_id" ]]; then docker image rm "$image" >/dev/null || result=1; fi
    fi
  fi
  rm -rf -- "$scratch" || result=1
  df -h / /tmp "$RUNNER_TEMP" "$docker_root"
  exit "$result"
}
trap cleanup EXIT

if docker image inspect "$image" >/dev/null 2>&1; then
  echo 'Using pre-existing image; it will be preserved.'
else
  timeout 180s docker pull "$image"
  new_image=1
fi
image_id=$(docker image inspect --format '{{.Id}}' "$image")
echo "PHP fixture image: $image $image_id"
export FP_UID_RENDER_DIR="$scratch/config"
timeout 24m cargo test --locked --manifest-path crates/agent/Cargo.toml --lib \
  php_wp_host::live_tests::export_nonroot_container_pools \
  -- --ignored --exact --test-threads=1
for uid in 1001 1002; do
  test -s "$scratch/config/site-$uid.conf"
  docker run --rm "${common[@]}" --user "$uid:$uid" --entrypoint php "$image_id" \
    -n /fixture-tools/init.php "$uid"
done
for uid in 1001 1002; do
  docker run -d --rm --name "$prefix-$uid" "${common[@]}" --user "$uid:$uid" \
    --entrypoint php-fpm "$image_id" -n -F -y "/fixture/config/site-$uid.conf" >/dev/null
done
for uid in 1001 1002; do
  ready=0
  for attempt in $(seq 1 30); do
    if docker exec "$prefix-$uid" php -n /fixture-tools/request.php "$uid" >/dev/null 2>&1; then
      ready=1
      break
    fi
    sleep 1
  done
  test "$ready" == 1 || { echo "FPM $uid failed readiness" >&2; exit 1; }
  if [[ "$uid" == 1001 ]]; then docker exec "$prefix-$uid" php-fpm -v; fi
  docker exec "$prefix-$uid" php -n /fixture-tools/check-os.php "$uid"
  docker exec "$prefix-$uid" php -n /fixture-tools/request.php "$uid"
done
echo 'Both real non-root FPM masters and OS permission boundaries passed.'
