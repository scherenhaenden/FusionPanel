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
for lane in 3 4 8; do
  echo "Starting real hosting lane $lane"
  timeout 35m bash "$root/tests/e2e/hosting/fixtures/sprint$lane/run.sh"
done
df -h / /tmp "$docker_root"
docker system df
