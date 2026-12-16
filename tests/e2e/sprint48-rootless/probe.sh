#!/usr/bin/env bash
# Probe only on a disposable hosted runner. Never install packages, change
# sysctls/AppArmor, use sudo or run a privileged container.
set -euo pipefail
[[ ${GITHUB_ACTIONS:-} == true && ${RUNNER_ENVIRONMENT:-} == github-hosted && $(id -u) != 0 ]] || {
  echo 'BLOCKED: non-root GitHub-hosted runner required'; exit 2;
}
[[ $(uname -m) == x86_64 && ${GITHUB_RUN_ID:-} =~ ^[0-9]+$ && -n ${RUNNER_TEMP:-} ]] || exit 2
test "$(df -Pk /tmp | awk 'NR==2 {print $4}')" -ge 5242880 || {
  echo 'BLOCKED: less than 5 GiB free'; exit 2;
}
umask 077
scratch=$(mktemp -d /tmp/fp48.XXXXXXXX)
unit="fp-s48-rootless-${GITHUB_RUN_ID}-${GITHUB_RUN_ATTEMPT:-1}-$$.scope"
cleanup() {
  set +e
  # Only stop the transient scope created by this invocation.
  systemctl --user stop "$unit" >/dev/null 2>&1
  if [[ "$scratch" == /tmp/fp48.* ]]; then rm -rf -- "$scratch"; fi
}
trap cleanup EXIT
mkdir -p "$scratch/home" "$scratch/podman-run" "$scratch/tmp"
echo "Runner $(uname -m); cgroup filesystem $(stat -fc %T /sys/fs/cgroup)"
for tool in podman systemd-run systemctl curl sha256sum; do
  if ! command -v "$tool" >/dev/null; then
    echo "BLOCKED: required tool unavailable: $tool"; exit 2
  fi
done
podman --version
# Isolate Podman storage. No image or container is created.
if ! rootless=$(timeout 30 podman --root "$scratch/podman-root" --runroot "$scratch/podman-run" \
    --tmpdir "$scratch/tmp" --storage-driver=vfs info --format '{{.Host.Security.Rootless}}' 2>"$scratch/podman.err"); then
  if grep -qiE 'subuid|subgid|newuidmap|newgidmap|user namespace|cannot clone' "$scratch/podman.err"; then
    echo 'BLOCKED: Podman reported user namespace or UID/GID mapping failure'
  elif grep -qiE 'systemd|cgroup|dbus' "$scratch/podman.err"; then
    echo 'BLOCKED: Podman reported systemd, D-Bus or cgroup failure'
  elif grep -qiE 'permission denied|operation not permitted|apparmor' "$scratch/podman.err"; then
    echo 'BLOCKED: Podman reported an access or AppArmor denial'
  else
    echo 'BLOCKED: rootless Podman info failed or timed out'
  fi
  # The info command does not authenticate to registries. Print only a
  # bounded diagnostic, with filesystem paths and URLs removed.
  python3 - "$scratch/podman.err" <<'PYDIAG'
import re, sys
from pathlib import Path
text = Path(sys.argv[1]).read_text(errors="replace")[:2000]
text = re.sub(r"https?://[^\s]+", "<url>", text)
text = re.sub(r"/\S+", "<path>", text)
for line in text.splitlines()[:3]:
    print("Podman diagnostic:", "".join(c for c in line if c.isprintable())[:300])
PYDIAG
  exit 2
fi
[[ "$rootless" == true ]] || { echo 'BLOCKED: Podman is not rootless'; exit 2; }
echo 'Podman reports rootless=true'
# Use only the runner's existing network helper. Do not install host packages.
if ! command -v slirp4netns >/dev/null; then
  echo 'BLOCKED: K3s rootless prerequisite unavailable: slirp4netns'; exit 2
fi
if ! timeout 20 systemd-run --user --scope --quiet --property=Delegate=yes \
    /bin/sh -c 'p=$(sed -n "s/^0:://p" /proc/self/cgroup); test -n "$p" && test -w "/sys/fs/cgroup$p/cgroup.subtree_control" && test -s "/sys/fs/cgroup$p/cgroup.controllers"' \
    >"$scratch/delegate.log" 2>&1; then
  echo 'BLOCKED: user systemd scope with writable cgroup v2 delegation unavailable'
  exit 2
fi
echo 'Delegated user scope available'
if ! command -v rootlesskit >/dev/null; then
  mkdir -p "$scratch/bin"
  rootless_release=https://github.com/rootless-containers/rootlesskit/releases/download/v2.3.4
  curl -fsSL --max-time 120 --max-filesize 30000000 \
    "$rootless_release/rootlesskit-x86_64.tar.gz" -o "$scratch/rootlesskit.tar.gz"
  # SHA256SUMS from the official v2.3.4 release, pinned in this fixture.
  printf '%s  %s\n' 86639a7d1af2b37413cf98d390b4c38597b88d6ab48749985c0ea30b6fb9eed7 \
    "$scratch/rootlesskit.tar.gz" | sha256sum --check --status
  tar -xzf "$scratch/rootlesskit.tar.gz" -C "$scratch/bin" --no-same-owner --no-same-permissions rootlesskit
  chmod 700 "$scratch/bin/rootlesskit"
  export PATH="$scratch/bin:$PATH"
  echo 'RootlessKit v2.3.4 downloaded to private scratch and checksum verified'
fi
# Check user/network namespace creation before downloading K3s. This creates
# only transient namespaces and does not change host policy.
if ! timeout --kill-after=5 25 rootlesskit --net=slirp4netns --disable-host-loopback \
    /bin/true >"$scratch/rootlesskit.log" 2>&1; then
  if grep -qiE 'apparmor|operation not permitted|permission denied' "$scratch/rootlesskit.log"; then
    echo 'BLOCKED: RootlessKit user/network namespace denied by host policy or permissions'
  elif grep -qiE 'newuidmap|newgidmap|uid.map|gid.map' "$scratch/rootlesskit.log"; then
    echo 'BLOCKED: RootlessKit UID/GID mapping unavailable'
  else
    echo 'BLOCKED: RootlessKit slirp4netns namespace test failed or timed out'
  fi
  exit 2
fi
echo 'RootlessKit slirp4netns namespace test passed'
base='https://github.com/k3s-io/k3s/releases/download/v1.32.0%2Bk3s1'
curl -fsSL --max-time 180 --max-filesize 180000000 "$base/k3s" -o "$scratch/k3s"
curl -fsSL --max-time 60 --max-filesize 65536 "$base/sha256sum-amd64.txt" -o "$scratch/checksums"
(cd "$scratch"; grep -E '^[0-9a-f]{64}  k3s$' checksums | sed 's/  k3s$/  k3s/' | sha256sum --check --status)
chmod 700 "$scratch/k3s"
port=$(python3 - <<'PY'
import socket
with socket.socket() as s:
    s.bind(('127.0.0.1', 0))
    print(s.getsockname()[1])
PY
)
# A transient delegated user scope, private state and a bounded resource budget.
systemd-run --user --scope --quiet --unit="$unit" --property=Delegate=yes \
  --property=MemoryMax=3G --property=CPUQuota=200% --property=TasksMax=1024 \
  env HOME="$scratch/home" "$scratch/k3s" server --rootless \
  --data-dir "$scratch/data" --write-kubeconfig "$scratch/kubeconfig" \
  --https-listen-port "$port" --disable traefik --disable servicelb \
  --disable metrics-server --disable local-storage --disable coredns \
  --disable-network-policy >"$scratch/k3s.log" 2>&1 &
launcher=$!
ready=false
for _ in $(seq 1 90); do
  if ! kill -0 "$launcher" 2>/dev/null; then break; fi
  if [[ -s "$scratch/kubeconfig" ]] && timeout 4 "$scratch/k3s" kubectl \
      --kubeconfig "$scratch/kubeconfig" get --raw=/readyz >/dev/null 2>&1; then ready=true; break; fi
  sleep 2
done
if [[ "$ready" != true ]]; then
  # Do not publish raw K3s logs or kubeconfig, which may contain credentials.
  if grep -qiE 'apparmor|operation not permitted|permission denied' "$scratch/k3s.log"; then
    echo 'BLOCKED: K3s rootless startup reported an access or AppArmor denial'
  elif grep -qiE 'cgroup|delegat' "$scratch/k3s.log"; then
    echo 'BLOCKED: K3s rootless startup reported cgroup/delegation failure'
  else
    echo 'BLOCKED: K3s rootless did not become ready within the bounded startup window'
  fi
  exit 2
fi
kube() { timeout 30 "$scratch/k3s" kubectl --kubeconfig "$scratch/kubeconfig" "$@"; }
ns="fp-s48-${GITHUB_RUN_ID}-${GITHUB_RUN_ATTEMPT:-1}"
kube create namespace "$ns" >/dev/null
kube -n "$ns" create deployment probe --image=docker.io/library/busybox:1.36.1 -- \
  sh -c 'echo fp-s48-rootless-running; sleep 600' >/dev/null
timeout 150 "$scratch/k3s" kubectl --kubeconfig "$scratch/kubeconfig" -n "$ns" \
  rollout status deployment/probe --timeout=140s >/dev/null
kube -n "$ns" logs deployment/probe | grep -q fp-s48-rootless-running
kube -n "$ns" scale deployment/probe --replicas=0 >/dev/null
kube -n "$ns" delete deployment probe --wait=true >/dev/null
kube delete namespace "$ns" --wait=true --timeout=60s >/dev/null
echo 'PASS: actual K3s rootless worker, running pod logs, scale and deletion'
echo 'NOTE: FusionPanel API/UI, TLS and metrics remain separate acceptance gates'
