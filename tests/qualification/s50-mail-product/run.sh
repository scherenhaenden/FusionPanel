#!/usr/bin/env bash
# Run only on a disposable hosted runner. All services stay in one isolated container.
set -euo pipefail
test "${GITHUB_ACTIONS:-}" = true
test "${RUNNER_ENVIRONMENT:-}" = github-hosted
test "$(id -u)" -ne 0
test "$(uname -m)" = x86_64
for tool in docker python3; do command -v "$tool" >/dev/null; done
docker_root=$(docker info --format '{{.DockerRootDir}}')
test -n "$docker_root"
df -h / /tmp "${RUNNER_TEMP:?}" "$docker_root"
for location in /tmp "$RUNNER_TEMP" "$docker_root"; do
  test "$(df -Pk "$location" | awk 'NR==2 {print $4}')" -ge 4194304
done
docker system df
id="${GITHUB_RUN_ID:?}-${GITHUB_RUN_ATTEMPT:?}"
[[ "$id" =~ ^[0-9]+-[0-9]+$ ]]
container="fp-s50-product-mail-$id"
image="fp-s50-product-mail:$id"
label="fusionpanel.s50.product-mail=$id"
if docker container inspect "$container" >/dev/null 2>&1 || docker image inspect "$image" >/dev/null 2>&1; then
  echo "Fixture name collision" >&2; exit 1
fi
cleanup() {
  local rc=$?
  trap - EXIT
  if test "$(docker container inspect --format '{{index .Config.Labels "fusionpanel.s50.product-mail"}}' "$container" 2>/dev/null || true)" = "$id"; then
    docker container rm -f "$container" >/dev/null || rc=1
  fi
  if test "$(docker image inspect --format '{{index .Config.Labels "fusionpanel.s50.product-mail"}}' "$image" 2>/dev/null || true)" = "$id"; then
    docker image rm "$image" >/dev/null || rc=1
  fi
  docker system df || true
  exit "$rc"
}
trap cleanup EXIT
root=$(cd "$(dirname "$0")/../../.." && pwd)
fixture="$root/tests/e2e/network-services/fixtures"
docker build --label "$label" -t "$image" -f "$fixture/sprint50/Dockerfile" "$fixture"
docker run -d --name "$container" --label "$label" --network none \
  --memory 768m --memory-swap 768m --cpus 1.5 --pids-limit 256 \
  --entrypoint /bin/sh "$image" -ec \
  'openssl genpkey -algorithm RSA -pkeyopt rsa_keygen_bits:2048 -out /run/fp-dkim-private.pem 2>/dev/null; chmod 600 /run/fp-dkim-private.pem; exec /usr/local/bin/mail-dkim-entrypoint.sh' >/dev/null
docker cp "${CARGO_TARGET_DIR:?}/debug/fusionpanel-api" "$container:/tmp/fusionpanel-api"
docker cp "$CARGO_TARGET_DIR/debug/fusionpanel-agent" "$container:/tmp/fusionpanel-agent"
docker cp "$root/tests/qualification/s50-mail-product/live.py" "$container:/tmp/fp-s50-live.py"
ready=0
for _ in $(seq 1 60); do
  if docker exec "$container" postfix status >/dev/null 2>&1 &&
     docker exec "$container" test -S /var/run/dovecot/login/imap; then ready=1; break; fi
  sleep 1
done
test "$ready" = 1 || { echo "BLOCKED: isolated mail services did not start" >&2; exit 1; }
# This gate qualifies the managed mail maps and authentication. DKIM is
# independently qualified by the DNSSEC/DKIM service fixture.
docker exec "$container" postconf -e 'smtpd_milters =' 'non_smtpd_milters ='
docker exec "$container" postfix reload
timeout 6m docker exec "$container" python3 /tmp/fp-s50-live.py
