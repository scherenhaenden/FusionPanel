#!/usr/bin/env bash
set -euo pipefail

script_dir=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
repo_root=$(cd "$script_dir/../../.." && pwd)
browser_dir="$repo_root/tests/e2e/browser"

state_dir=$(mktemp -d /tmp/fusionpanel-sprint14-e2e.XXXXXX)
registry_name="fp-s14-reg-$$"
api_pid=""
agent_pid=""
tls_pid=""

cleanup() {
  local rc=$?
  trap - EXIT INT TERM
  [ -n "$agent_pid" ] && kill "$agent_pid" >/dev/null 2>&1 || true
  [ -n "$api_pid" ] && kill "$api_pid" >/dev/null 2>&1 || true
  [ -n "$tls_pid" ] && kill "$tls_pid" >/dev/null 2>&1 || true
  docker rm -f "$registry_name" >/dev/null 2>&1 || true
  docker ps -aq --filter "label=fusionpanel.node_id" --filter "name=fp-dep-" | xargs -r docker rm -f >/dev/null 2>&1 || true
  rm -rf -- "$state_dir"
  exit "$rc"
}
trap cleanup EXIT INT TERM

# 1. Build binaries & frontend
RUST_MIN_STACK=33554432 cargo build --locked --offline --manifest-path "$repo_root/Cargo.toml" -p fusionpanel-api -p fusionpanel-cli
RUST_MIN_STACK=33554432 cargo build --locked --offline --manifest-path "$repo_root/crates/agent/Cargo.toml" --bin fusionpanel-agent
npm --prefix "$repo_root/frontend" run build

# 2. Start local registry and push 3 digest-pinned fixtures (A=healthy, B=healthy, C=503 unhealthy)
reg_port=$(python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1",0)); print(s.getsockname()[1]); s.close()')
docker run -d --name "$registry_name" -p "127.0.0.1:${reg_port}:5000" registry:2.8.3 >/dev/null
for _ in $(seq 1 30); do
  curl -fsS "http://127.0.0.1:${reg_port}/v2/" >/dev/null 2>&1 && break
  sleep 0.2
done

build_and_push() {
  local tag="$1" body="$2" hstatus="$3"
  local full="127.0.0.1:${reg_port}/fp-s14:${tag}"
  docker build --build-arg "REV_BODY=${body}" --build-arg "HEALTH_STATUS=${hstatus}" -t "$full" "$script_dir/fixtures" >/dev/null
  docker push "$full" >/dev/null
  docker inspect --format='{{index .RepoDigests 0}}' "$full"
}

export FUSIONPANEL_S14_DIGEST_A=$(build_and_push "rev-a" "revision-a-ok" "200")
export FUSIONPANEL_S14_DIGEST_B=$(build_and_push "rev-b" "revision-b-ok" "200")
export FUSIONPANEL_S14_DIGEST_C=$(build_and_push "rev-c" "revision-c-bad" "503")

# 3. Start local TLS reverse proxy reading FUSIONPANEL_DEPLOY_ROUTES_DIR/app.sprint14.local.upstream
routes_dir="$state_dir/routes"
deploy_state_dir="$state_dir/deploy_state"
mkdir -p "$routes_dir" "$deploy_state_dir"
openssl req -x509 -newkey rsa:2048 -nodes -days 1 \
  -keyout "$state_dir/tls.key" -out "$state_dir/tls.crt" \
  -subj "/CN=app.sprint14.local" >/dev/null 2>&1
tls_port=$(python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1",0)); print(s.getsockname()[1]); s.close()')
node -e '
const fs = require("fs");
const http = require("http");
const https = require("https");
const path = require("path");
const routesDir = process.argv[1];
const port = Number(process.argv[2]);
const key = fs.readFileSync(process.argv[3]);
const cert = fs.readFileSync(process.argv[4]);
https.createServer({ key, cert }, (req, res) => {
  const upFile = path.join(routesDir, "app.sprint14.local.upstream");
  if (!fs.existsSync(upFile)) { res.writeHead(502); return res.end("no route"); }
  const line = fs.readFileSync(upFile, "utf8").trim();
  const m = line.match(/127\.0\.0\.1:(\d+)/);
  if (!m) { res.writeHead(502); return res.end("bad route"); }
  const pReq = http.request({ host: "127.0.0.1", port: Number(m[1]), path: req.url, method: req.method }, (pRes) => {
    res.writeHead(pRes.statusCode, pRes.headers);
    pRes.pipe(res);
  });
  pReq.on("error", () => { res.writeHead(502); res.end("upstream err"); });
  req.pipe(pReq);
}).listen(port, "127.0.0.1");
' "$routes_dir" "$tls_port" "$state_dir/tls.key" "$state_dir/tls.crt" &
tls_pid=$!

# 4. Start API + seed admin + start agent
api_port=$(python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1",0)); print(s.getsockname()[1]); s.close()')
admin_token=$(head -c 24 /dev/urandom | od -An -tx1 | tr -d ' \n')
e2e_pass=$(head -c 16 /dev/urandom | od -An -tx1 | tr -d ' \n')
db_path="$state_dir/fusionpanel.db"

FUSIONPANEL_ADMIN_TOKEN="$admin_token" \
FUSIONPANEL_DATABASE_URL="$db_path" \
FUSIONPANEL_LISTEN="127.0.0.1:${api_port}" \
FUSIONPANEL_FRONTEND_DIR="$repo_root/frontend/dist" \
FUSIONPANEL_COOKIE_SECURE="false" \
  "$repo_root/target/debug/fusionpanel-api" >"$state_dir/api.log" 2>&1 &
api_pid=$!

for _ in $(seq 1 60); do
  curl -fsS "http://127.0.0.1:${api_port}/v1/health" >/dev/null 2>&1 && break
  sleep 0.25
done

"$repo_root/target/debug/fusionpanel-cli" --json bootstrap operator \
  --database-url "$db_path" \
  --username "e2e-admin" \
  --password "$e2e_pass" >/dev/null

FUSIONPANEL_AGENT_MODE="http" \
FUSIONPANEL_API_URL="http://127.0.0.1:${api_port}" \
FUSIONPANEL_ADMIN_TOKEN="$admin_token" \
FUSIONPANEL_NODE_NAME="sprint14-node" \
FUSIONPANEL_DEPLOY_STATE_DIR="$deploy_state_dir" \
FUSIONPANEL_DEPLOY_ROUTES_DIR="$routes_dir" \
  "$repo_root/crates/agent/target/debug/fusionpanel-agent" >"$state_dir/agent.log" 2>&1 &
agent_pid=$!

export FUSIONPANEL_FRONTEND_URL="http://127.0.0.1:${api_port}"
export FUSIONPANEL_S14_TLS_PORT="$tls_port"
export FUSIONPANEL_E2E_USERNAME="e2e-admin"
export FUSIONPANEL_E2E_PASSWORD="$e2e_pass"

"$browser_dir/node_modules/.bin/playwright" test \
  --config "$script_dir/playwright.sprint14.config.mjs"
