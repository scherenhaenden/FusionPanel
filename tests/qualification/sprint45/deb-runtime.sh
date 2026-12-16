#!/usr/bin/env bash
# Runs inside an unprivileged, network-isolated distribution container.
set -euo pipefail
test "$(id -u)" -ne 0
expected_id=$1
expected_version=$2
. /etc/os-release
test "$ID" = "$expected_id"
test "$VERSION_ID" = "$expected_version"
echo "Checking extracted package on $ID $VERSION_ID"
work=$(mktemp -d)
api_pid=
cleanup() {
  status=$?
  if [[ -n "$api_pid" ]]; then
    kill "$api_pid" 2>/dev/null || true
    wait "$api_pid" 2>/dev/null || true
  fi
  rm -rf -- "$work"
  exit "$status"
}
trap cleanup EXIT
trap 'exit 130' INT TERM
dpkg-deb --field /input/package.deb Package Version Architecture Depends
test "$(dpkg-deb --field /input/package.deb Package)" = fusionpanel
test "$(dpkg-deb --field /input/package.deb Architecture)" = amd64
dpkg-deb --extract /input/package.deb "$work/root"
root="$work/root"
for binary in fusionpanel-api fusionpanel-cli fusionpanel-agent fusionpanel-nginx-helper; do
  test -x "$root/usr/bin/$binary"
  ldd "$root/usr/bin/$binary" > "$work/ldd"
  cat "$work/ldd"
  if grep -F 'not found' "$work/ldd"; then exit 1; fi
done
test -f "$root/usr/share/fusionpanel/frontend/dist/index.html"
for unit in fusionpanel.service fusionpanel-agent.service fusionpanel-nginx-helper.service; do
  test -f "$root/lib/systemd/system/$unit"
done
export HOME="$work" FUSIONPANEL_ADMIN_TOKEN=fixture-only
export FUSIONPANEL_LISTEN=127.0.0.1:18765
export FUSIONPANEL_DATABASE_URL="$work/panel.sqlite"
export FUSIONPANEL_FRONTEND_DIR="$root/usr/share/fusionpanel/frontend/dist"
"$root/usr/bin/fusionpanel-api" > "$work/api.log" 2>&1 &
api_pid=$!
ready=false
for _ in $(seq 1 120); do
  if ! kill -0 "$api_pid" 2>/dev/null; then
    cat "$work/api.log"
    exit 1
  fi
  if (exec 3<>/dev/tcp/127.0.0.1/18765) 2>/dev/null; then
    ready=true
    break
  fi
  sleep 0.25
done
if [[ "$ready" != true ]]; then cat "$work/api.log"; exit 1; fi
if ! "$root/usr/bin/fusionpanel-cli" --server http://127.0.0.1:18765 --json health > "$work/health" 2> "$work/cli.log"; then
  cat "$work/cli.log" "$work/api.log"
  exit 1
fi
grep -Eq '"status"[[:space:]]*:[[:space:]]*"ok"' "$work/health"
exec 3<>/dev/tcp/127.0.0.1/18765
printf 'GET / HTTP/1.0\r\nHost: localhost\r\n\r\n' >&3
cat <&3 > "$work/frontend-response"
exec 3>&-
grep -Eq '^HTTP/1\.[01] 200' "$work/frontend-response"
grep -qi '<html' "$work/frontend-response"
if FUSIONPANEL_AGENT_MODE=invalid-fixture-mode "$root/usr/bin/fusionpanel-agent" > "$work/agent.log" 2>&1; then
  echo "Agent unexpectedly accepted an invalid mode" >&2
  exit 1
fi
if "$root/usr/bin/fusionpanel-nginx-helper" --invalid-fixture-argument > "$work/helper.log" 2>&1; then
  echo "Helper unexpectedly accepted invalid arguments" >&2
  exit 1
fi
echo "PASS $ID $VERSION_ID: extraction, dynamic linkage, API, CLI, frontend and binary error paths"
