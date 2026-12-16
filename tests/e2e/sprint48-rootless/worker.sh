#!/usr/bin/env bash
set -euo pipefail
[[ ${GITHUB_ACTIONS:-} == true && ${RUNNER_ENVIRONMENT:-} == github-hosted && $(id -u) != 0 ]] || {
  echo 'Requires an unprivileged GitHub-hosted runner' >&2
  exit 1
}
test "$(uname -m)" = x86_64
test "$(cat /proc/sys/net/ipv4/ip_forward)" = 1 || {
  echo 'BLOCKED: K3s rootless requires existing ip_forward=1; no host changes permitted' >&2
  exit 1
}
command -v systemd-run >/dev/null
systemctl --user show-environment >/dev/null
unshare --user --map-root-user --net true
test "$(df -Pk "$HOME" | awk 'NR==2 {print $4}')" -ge 10485760
umask 077
dir=$(mktemp -d "$HOME/.fp-s48-XXXXXXXX")
unit="fp-s48-worker-${GITHUB_RUN_ID:?}-${GITHUB_RUN_ATTEMPT:?}"
description="FP-S48-${GITHUB_RUN_ID}-${GITHUB_RUN_ATTEMPT}"
cleanup() {
  status=$?
  actual=$(systemctl --user show "$unit.service" --property=Description --value 2>/dev/null || true)
  if [[ "$actual" == "$description" ]]; then
    systemctl --user stop "$unit.service" >/dev/null 2>&1 || true
    systemctl --user reset-failed "$unit.service" >/dev/null 2>&1 || true
  fi
  rm -rf -- "$dir"
  df -h "$HOME" /tmp
  exit "$status"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
mkdir "$dir/home" "$dir/tools" "$dir/downloads"
cd "$dir/downloads"
# Download tools into private scratch only; no package installation.
apt-get download slirp4netns libslirp0
for package in ./*.deb; do dpkg-deb -x "$package" "$dir/tools"; done
export LD_LIBRARY_PATH="$dir/tools/usr/lib/x86_64-linux-gnu"
export PATH="$dir/tools/usr/bin:$PATH"
if ldd "$dir/tools/usr/bin/slirp4netns" | grep -F 'not found'; then
  echo 'BLOCKED: slirp4netns runtime libraries unavailable' >&2
  exit 1
fi
"$dir/tools/usr/bin/slirp4netns" --version
release='https://github.com/k3s-io/k3s/releases/download/v1.32.0%2Bk3s1'
curl -fsSL --retry 3 --max-time 180 "$release/k3s" -o k3s
curl -fsSL --retry 3 --max-time 60 "$release/sha256sum-amd64.txt" -o sums
grep '  k3s$' sums | sha256sum --check --status
install -m 700 k3s "$dir/k3s"
base=https://dl.k8s.io/release/v1.32.0/bin/linux/amd64
curl -fsSL --retry 3 --max-time 120 "$base/kubectl" -o kubectl
curl -fsSL --retry 3 --max-time 60 "$base/kubectl.sha256" -o kubectl.sha256
printf '%s  kubectl\n' "$(cat kubectl.sha256)" | sha256sum --check --status
install -m 700 kubectl "$dir/kubectl"
# Resolve the public image tag to a content digest and verify the returned manifest.
curl -fsSL --retry 3 --max-time 60 \
  'https://auth.docker.io/token?service=registry.docker.io&scope=repository:nginxinc/nginx-unprivileged:pull' -o registry-token
registry_token=$(python3 -c 'import json; print(json.load(open("registry-token"))["token"])')
curl -fsSL --retry 3 --max-time 60 -D manifest.headers -o manifest.json \
  -H "Authorization: Bearer $registry_token" \
  -H 'Accept: application/vnd.oci.image.index.v1+json, application/vnd.docker.distribution.manifest.list.v2+json, application/vnd.docker.distribution.manifest.v2+json' \
  'https://registry-1.docker.io/v2/nginxinc/nginx-unprivileged/manifests/stable-alpine'
unset registry_token
digest=$(awk 'tolower($1)=="docker-content-digest:" {gsub("\r","",$2); print $2}' manifest.headers)
[[ "$digest" =~ ^sha256:[a-f0-9]{64}$ ]]
test "$(sha256sum manifest.json | cut -d' ' -f1)" = "${digest#sha256:}"
image="docker.io/nginxinc/nginx-unprivileged@$digest"
port=$(python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1",0)); print(s.getsockname()[1]); s.close()')
# A transient user service provides the cgroup delegation required by K3s.
# No system service, sysctl, AppArmor or host package is changed.
systemd-run --user --unit="$unit" --description="$description" \
  --property="Delegate=cpu cpuset memory pids" --property=MemoryMax=3G --property=TasksMax=512 \
  --property=CPUQuota=200% --property=TimeoutStopSec=15s --property=KillMode=control-group \
  --property="StandardOutput=append:$dir/k3s.log" --property="StandardError=append:$dir/k3s.log" \
  --setenv="HOME=$dir/home" --setenv="PATH=$PATH" --setenv="LD_LIBRARY_PATH=$LD_LIBRARY_PATH" \
  "$dir/k3s" server --rootless --snapshotter=native --data-dir="$dir/data" \
  --write-kubeconfig="$dir/kubeconfig" --write-kubeconfig-mode=0600 --https-listen-port="$port" \
  --disable=traefik --disable=servicelb --disable=local-storage --disable-network-policy >/dev/null
ready=false
for _ in $(seq 1 120); do
  if [[ -s "$dir/kubeconfig" ]] && "$dir/kubectl" --kubeconfig="$dir/kubeconfig" \
    --request-timeout=3s get --raw=/readyz >/dev/null 2>&1; then ready=true; break; fi
  if ! systemctl --user is-active --quiet "$unit.service"; then break; fi
  sleep 2
done
if [[ "$ready" != true ]]; then
  echo 'BLOCKED: rootless K3s did not become ready; diagnostic classes:' >&2
  grep -Ei 'fatal|permission denied|operation not permitted|failed to (start|create)|cgroup|slirp|apparmor' "$dir/k3s.log" \
    | sed -E 's/[a-fA-F0-9]{32,}/[REDACTED]/g' | tail -15 >&2 || true
  exit 1
fi
export FP_S48_WORKER_DIR="$dir" FP_S48_WORKER_IMAGE="$image"
cd "${GITHUB_WORKSPACE:?}"
node tests/e2e/sprint48-rootless/worker.mjs
