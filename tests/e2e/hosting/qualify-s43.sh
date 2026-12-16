#!/usr/bin/env bash
# Run only on a disposable hosted runner. Each fixture owns and removes its stack.
set -euo pipefail
test "${RUNNER_ENVIRONMENT:-}" = github-hosted
test "$(id -u)" -ne 0
root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../../.." && pwd)
docker_root=$(docker info --format '{{.DockerRootDir}}')
test -n "$docker_root"
df -h / /tmp "$docker_root"
docker system df
for path in / /tmp "$docker_root"; do
  test "$(df -Pk "$path" | awk 'NR==2 {print $4}')" -ge 2097152
done
export CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
export RUST_MIN_STACK=33554432 npm_config_maxsockets=4
# Build the identical Nginx dependency layer once for all three isolated lanes.
export FUSIONPANEL_S43_NODE_BASE="fusionpanel-s43-node-base:${GITHUB_RUN_ID:?}-${GITHUB_RUN_ATTEMPT:?}"
if docker image inspect "$FUSIONPANEL_S43_NODE_BASE" >/dev/null 2>&1; then
  echo "Refusing to overwrite an existing fixture image" >&2
  exit 2
fi
cleanup_base() { docker image rm "$FUSIONPANEL_S43_NODE_BASE" >/dev/null 2>&1 || true; }
trap cleanup_base EXIT
for attempt in 1 2 3; do
  if DOCKER_BUILDKIT=0 docker build -f "$root/tests/e2e/hosting/fixtures/sprint3/Dockerfile.node-base" -t "$FUSIONPANEL_S43_NODE_BASE" "$root/tests/e2e/hosting/fixtures/sprint3"; then
    break
  fi
  test "$attempt" -lt 3 || exit 1
  sleep 10
done
for lane in 3 4 8; do
  echo "Starting real hosting lane $lane"
  timeout 35m bash "$root/tests/e2e/hosting/fixtures/sprint$lane/run.sh"
done
df -h / /tmp "$docker_root"
docker system df
