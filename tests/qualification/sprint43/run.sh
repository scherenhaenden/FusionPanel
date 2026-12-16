#!/usr/bin/env bash
set -euo pipefail
umask 077
[[ "${GITHUB_ACTIONS:-}" == true && "${RUNNER_ENVIRONMENT:-}" == github-hosted && "${GITHUB_REF:-}" == refs/heads/test/s43-host-acceptance ]] || {
  echo "This fixture only runs on the explicitly selected GitHub-hosted branch."; exit 1;
}
here=$(cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d "${RUNNER_TEMP:?}/fp-s43.XXXXXX")
etc=/etc/fp-s43-acceptance
site=/srv/fusionpanel/sites/example.test
project=$(python3 -c 'import uuid; print(uuid.uuid4())')
container="fp-s43-ssh-${GITHUB_RUN_ID}"
container_created=0
compose_used=0
runtime_created=0
runtime=/run/user/$(id -u)
daemon_pid=
receiver_pid=
mounted=0
created_etc=0
created_site=0
installed_pack=0
cleanup() {
  local original=$? failed=0
  set +e
  if [[ "$compose_used" == 1 ]]; then
    sudo docker compose --env-file /dev/null -p "fp-$project" -f "$etc/compose.yml" down --remove-orphans --volumes || failed=1
  fi
  if [[ "$container_created" == 1 ]]; then
    docker rm -f "$container" >/dev/null 2>&1 || failed=1
  fi
  [[ -n "$receiver_pid" ]] && kill "$receiver_pid" 2>/dev/null
  if [[ -n "$daemon_pid" ]]; then
    kill -- "-$daemon_pid" 2>/dev/null
    for _ in $(seq 1 5); do kill -0 "$daemon_pid" 2>/dev/null || break; sleep 1; done
    kill -KILL -- "-$daemon_pid" 2>/dev/null
    wait "$daemon_pid" 2>/dev/null
  fi
  if [[ "$mounted" == 1 ]] && ! sudo umount "$tmp/disk"; then
    echo "Cleanup failed: disposable filesystem remains mounted at $tmp/disk"
    exit 1
  fi
  if [[ "$created_site" == 1 ]]; then
    sudo rm -rf -- "$site"
    sudo rmdir --ignore-fail-on-non-empty /srv/fusionpanel/sites /srv/fusionpanel 2>/dev/null
  fi
  [[ "$runtime_created" == 1 ]] && sudo rmdir "$runtime" 2>/dev/null
  [[ "$created_etc" == 1 ]] && sudo rm -rf -- "$etc"
  [[ "$installed_pack" == 1 ]] && sudo rm -f /usr/local/bin/pack
  rm -rf -- "$tmp"
  if [[ "$failed" == 1 ]]; then
    echo "Disposable fixture cleanup failed"
    exit 1
  fi
  echo "Disposable fixture cleanup finished"
  exit "$original"
}
trap cleanup EXIT
trap 'exit 130' INT TERM
[[ ! -e "$etc" && ! -e "$site" && ! -e /usr/local/bin/pack ]] || { echo "Fixture paths already exist"; exit 1; }
[[ ! -S "$runtime/docker.sock" ]] || { echo "Rootless socket already exists"; exit 1; }
mkdir -p "$tmp/disk" "$tmp/results"
# A fixed-size filesystem bounds the rootless build image store.
truncate -s 6G "$tmp/docker.img"
mkfs.ext4 -q -F "$tmp/docker.img"
sudo mount -o loop "$tmp/docker.img" "$tmp/disk"
mounted=1
sudo chown "$(id -u):$(id -g)" "$tmp/disk"
if [[ ! -d "$runtime" ]]; then
  sudo install -d -m 700 -o "$(id -u)" -g "$(id -g)" "$runtime"
  runtime_created=1
fi
[[ -O "$runtime" && $(stat -c %a "$runtime") == 700 ]]
export XDG_RUNTIME_DIR="$runtime"
command -v dockerd-rootless.sh >/dev/null
setsid dockerd-rootless.sh --data-root "$tmp/disk/data" --exec-root "$tmp/disk/exec" --pidfile "$tmp/rootless.pid" >"$tmp/rootless.log" 2>&1 &
daemon_pid=$!
for _ in $(seq 1 60); do
  [[ -S "$runtime/docker.sock" ]] && docker --host "unix://$runtime/docker.sock" info >/dev/null 2>&1 && break
  kill -0 "$daemon_pid" 2>/dev/null || { tail -n 40 "$tmp/rootless.log"; exit 1; }
  sleep 1
done
export DOCKER_HOST="unix://$runtime/docker.sock"
docker info >/dev/null
curl -fsSL --max-time 120 -o "$tmp/pack.tgz" https://github.com/buildpacks/pack/releases/download/v0.40.11/pack-v0.40.11-linux.tgz
curl -fsSL --max-time 60 -o "$tmp/pack.sha256" https://github.com/buildpacks/pack/releases/download/v0.40.11/pack-v0.40.11-linux.tgz.sha256
expected=$(awk '{print $1}' "$tmp/pack.sha256")
[[ "$expected" =~ ^[0-9a-fA-F]{64}$ ]]
echo "$expected  $tmp/pack.tgz" | sha256sum -c -
tar -xzf "$tmp/pack.tgz" -C "$tmp" pack
sudo install -m 755 "$tmp/pack" /usr/local/bin/pack
installed_pack=1
pack version
docker pull paketobuildpacks/builder-jammy-base:latest
export FP_BUILDER
FP_BUILDER=$(docker image inspect --format '{{index .RepoDigests 0}}' paketobuildpacks/builder-jammy-base:latest)
export FP_GIT_URL=https://github.com/heroku/node-js-getting-started.git
export FP_GIT_REVISION
FP_GIT_REVISION=$(timeout 60 git ls-remote "$FP_GIT_URL" HEAD | awk 'NR==1 {print $1}')
[[ "$FP_GIT_REVISION" =~ ^[0-9a-f]{40}$ ]]
export FP_SCRATCH="$tmp/scratch"
mkdir -m 700 "$FP_SCRATCH"
timeout 20m "$FP_BIN" build | tee "$tmp/build.json"
tag=$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["tag"])' "$tmp/build.json")
docker image inspect "$tag" >/dev/null
docker image rm "$tag"
unset DOCKER_HOST
# All remaining Docker commands use the runner's disposable system daemon.
sudo install -d -m 700 "$etc"
created_etc=1
sudo install -d -m 755 "$site/target"
created_site=1
cat > "$tmp/compose.yml" <<'YAML'
services:
  app:
    image: alpine:3.20
    command: ["sleep", "600"]
    mem_limit: 64m
    cpus: 0.25
YAML
sudo install -m 644 "$tmp/compose.yml" "$etc/compose.yml"
sudo docker pull alpine:3.20
export FP_PROJECT="$project" FP_COMPOSE="$etc/compose.yml"
[[ -z $(sudo docker ps -aq --filter "label=com.docker.compose.project=fp-$project") ]]
compose_used=1
sudo env FP_PROJECT="$FP_PROJECT" FP_COMPOSE="$FP_COMPOSE" timeout 8m "$FP_BIN" compose
python3 "$here/receiver.py" "$tmp/results" &
receiver_pid=$!
for _ in $(seq 1 30); do
  python3 -c 'import socket; socket.create_connection(("127.0.0.1",14318),1).close()' 2>/dev/null && break
  sleep 1
done
FP_OTLP=http://127.0.0.1:14318 timeout 45 "$FP_BIN" telemetry
python3 - "$tmp/results" <<'PY'
import json,pathlib,sys
p=pathlib.Path(sys.argv[1])
m=json.loads((p/'metrics.json').read_text())
t=json.loads((p/'traces.json').read_text())
assert m['traceparent']==t['traceparent'] and m['traceparent'].startswith('00-12345678901234567890123456789012-')
metrics=m['body']['resourceMetrics'][0]['scopeMetrics'][0]['metrics']
assert len(metrics)==2 and all(x['sum']['dataPoints'] for x in metrics)
span=t['body']['resourceSpans'][0]['scopeSpans'][0]['spans'][0]
assert span['parentSpanId']=='1234567890123456' and span['traceId']=='12345678901234567890123456789012'
print('OTLP metrics and linked span verified')
PY
sudo ssh-keygen -q -t ed25519 -N '' -f "$etc/id"
sudo cp "$etc/id.pub" "$etc/authorized_keys"
sudo chmod 644 "$etc/authorized_keys"
! docker container inspect "$container" >/dev/null 2>&1
docker run -d --name "$container" --memory 256m --cpus 0.5 -p 127.0.0.1::22 \
  -v "$etc/authorized_keys:/fixture/authorized_keys:ro" \
  -v "$here/ssh-fixture.sh:/fixture/start.sh:ro" alpine:3.20 /bin/sh /fixture/start.sh >/dev/null
container_created=1
port=$(docker port "$container" 22/tcp | sed 's/.*://')
for _ in $(seq 1 90); do
  ssh-keyscan -T 2 -p "$port" 127.0.0.1 >"$tmp/known_hosts" 2>/dev/null && [[ -s "$tmp/known_hosts" ]] && break
  sleep 1
done
[[ -s "$tmp/known_hosts" ]] || { docker logs "$container"; exit 1; }
sudo install -m 644 "$tmp/known_hosts" "$etc/known_hosts"
echo 'fixture archive' > "$tmp/source"
tar -czf "$tmp/source.tar.gz" -C "$tmp" source
sudo install -m 600 "$tmp/source.tar.gz" "$etc/source.tar.gz"
hash=$(sha256sum "$tmp/source.tar.gz" | cut -d' ' -f1)
plan=00000000-0000-4000-8000-000000004302
sudo install -d -m 700 "$etc/state"
python3 - "$port" "$hash" "$plan" "$etc" "$site" >"$tmp/inventory.json" <<'PY'
import json,sys
port,_,plan,etc,site=sys.argv[1:]
print(json.dumps({plan:dict(domain='example.test',ssh_host='127.0.0.1',ssh_port=int(port),ssh_user='root',
 ssh_identity_file=etc+'/id',ssh_known_hosts=etc+'/known_hosts',source_archive=etc+'/source.tar.gz',
 target_root=site+'/target',previous_root=site+'/target-previous',target_database='fixture',
 state_directory=etc+'/state',nginx_include=etc+'/include.conf',probe_origin='http://127.0.0.1:18443')}))
PY
sudo install -m 600 "$tmp/inventory.json" "$etc/inventory.json"
sudo install -d -m 755 "$site/target-previous"
echo "# Managed FusionPanel migration root" | sudo tee "$etc/include.conf" >/dev/null
echo "root $site/target-previous;" | sudo tee -a "$etc/include.conf" >/dev/null
python3 - "$hash" "$plan" "$etc" "$site" >"$tmp/payload.json" <<'PY'
import json,sys
h,p,e,s=sys.argv[1:]
print(json.dumps(dict(plan_id=p,domain='example.test',source_archive_path=e+'/source.tar.gz',
 expected_sha256=h,target_document_root=s+'/target',target_database_name='fixture')))
PY
sudo install -m 600 "$tmp/payload.json" "$etc/payload.json"
sudo env FUSIONPANEL_MIGRATION_INVENTORY="$etc/inventory.json" FP_STAGE_PAYLOAD="$etc/payload.json" timeout 120 "$FP_BIN" stage
sudo test -f "$etc/state/$plan/journal.json"
sudo cmp "$etc/source.tar.gz" "$etc/state/$plan/source.tar.gz"
sudo env FUSIONPANEL_MIGRATION_INVENTORY="$etc/inventory.json" FP_STAGE_PAYLOAD="$etc/payload.json" timeout 120 "$FP_BIN" stage
echo "Real build, Compose, OTLP and SSH-backed migration staging verified."
echo "GPU, real CloudPanel and migration cutover/rollback require separate host acceptance."
