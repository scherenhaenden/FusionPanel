#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
TMP_DIR="$(mktemp -d /tmp/fp-s20-perf.XXXXXX)"
API_PID=""

cleanup() {
  set +e
  if [[ -n "$API_PID" ]]; then
    kill "$API_PID" 2>/dev/null || true
    wait "$API_PID" 2>/dev/null || true
  fi
  rm -rf "$TMP_DIR" >/dev/null 2>&1 || true
}
trap cleanup EXIT

cd "$ROOT_DIR"

CARGO_BUILD_JOBS=2 cargo build --offline --bin fusionpanel-api --bin fusionpanel-cli

API_PORT="$(python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1",0)); print(s.getsockname()[1]); s.close()')"
DB_PATH="$TMP_DIR/fusionpanel.db"

BOOTSTRAP_MS="$(python3 - "$ROOT_DIR/target/debug/fusionpanel-cli" "$DB_PATH" <<'PY'
import subprocess, sys, time
cli, db = sys.argv[1], sys.argv[2]
t0 = time.perf_counter()
subprocess.run([cli, "--json", "bootstrap", "operator", "--database-url", db, "--username", "perfadmin", "--password", "S20PerfPass!"], check=True, stdout=subprocess.DEVNULL)
ms = (time.perf_counter() - t0) * 1000.0
print(f"{ms:.2f}")
if ms > 2000.0:
    raise SystemExit(f"bootstrap budget exceeded: {ms:.2f}ms > 2000ms")
PY
)"
echo "cli_bootstrap_ms=${BOOTSTRAP_MS}"

env -u http_proxy -u https_proxy -u HTTP_PROXY -u HTTPS_PROXY \
  FUSIONPANEL_DATABASE_URL="$DB_PATH" \
  FUSIONPANEL_LISTEN="127.0.0.1:${API_PORT}" \
  FUSIONPANEL_ADMIN_TOKEN="s20-perf-token" \
  FUSIONPANEL_COOKIE_SECURE="false" \
  "$ROOT_DIR/target/debug/fusionpanel-api" >"$TMP_DIR/api.log" 2>&1 &
API_PID=$!

for _ in $(seq 1 30); do
  if env -u http_proxy -u https_proxy -u HTTP_PROXY -u HTTPS_PROXY curl -fsS "http://127.0.0.1:${API_PORT}/v1/health" >/dev/null 2>&1; then
    break
  fi
  sleep 0.25
done

env -u http_proxy -u https_proxy -u HTTP_PROXY -u HTTPS_PROXY python3 - "http://127.0.0.1:${API_PORT}" <<'PY'
import json, math, sys, time, urllib.request, http.cookiejar

base = sys.argv[1]
cj = http.cookiejar.CookieJar()
opener = urllib.request.build_opener(urllib.request.HTTPCookieProcessor(cj))

login_req = urllib.request.Request(
    f"{base}/v1/auth/login",
    data=json.dumps({"username": "perfadmin", "password": "S20PerfPass!"}).encode(),
    headers={"Content-Type": "application/json"},
    method="POST",
)
with opener.open(login_req, timeout=5) as resp:
    if resp.status != 200:
        raise SystemExit(f"login failed: {resp.status}")

budgets = [
    ("/v1/health", 150.0),
    ("/v1/websites", 250.0),
    ("/v1/nodes", 250.0),
    ("/v1/migrations", 250.0),
]

for path, limit_ms in budgets:
    samples = []
    for _ in range(20):
        t0 = time.perf_counter()
        with opener.open(f"{base}{path}", timeout=5) as resp:
            if resp.status != 200:
                raise SystemExit(f"{path} returned {resp.status}")
            resp.read()
        samples.append((time.perf_counter() - t0) * 1000.0)
    samples.sort()
    p95 = samples[math.ceil(0.95 * len(samples)) - 1]
    print(f"{path} p95_ms={p95:.2f} max_ms={samples[-1]:.2f} budget_ms={limit_ms:.2f}")
    if p95 > limit_ms:
        raise SystemExit(f"{path} p95 {p95:.2f}ms exceeded {limit_ms:.2f}ms")
PY
