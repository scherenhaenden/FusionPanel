#!/usr/bin/env bash
set -euo pipefail

test "${RUNNER_ENVIRONMENT:-}" = github-hosted
command -v podman >/dev/null
test "$(podman info --format '{{.Host.Security.Rootless}}')" = true
base=$(mktemp -d /tmp/p45.XXXXXX)
runroot=$(mktemp -d /tmp/r45.XXXXXX)
name="fp-s45-${GITHUB_RUN_ID}"
image="localhost/${name}:probe"
p=(podman --root "$base/store" --runroot "$runroot" --storage-driver vfs)
cleanup() {
  "${p[@]}" rm -f "$name" >/dev/null 2>&1 || true
  "${p[@]}" rmi -f "$image" >/dev/null 2>&1 || true
  "${p[@]}" unshare rm -rf -- "$base" "$runroot"
}
trap cleanup EXIT
df -h /tmp
test "$(df -Pk /tmp | awk 'NR==2 {print $4}')" -ge 8388608
mkdir "$base/context"
cat > "$base/context/Containerfile" <<'EOT'
FROM docker.io/library/ubuntu:24.04
RUN apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends systemd systemd-sysv dbus ca-certificates openssl passwd && rm -rf /var/lib/apt/lists/*
STOPSIGNAL SIGRTMIN+3
CMD ["/sbin/init"]
EOT
"${p[@]}" build --tag "$image" "$base/context"
"${p[@]}" run -d --name "$name" --label "fusionpanel.probe=$name" --systemd=always --cgroupns=private --network none --memory=1g --cpus=1 --pids-limit=256 "$image"
ready=false
for attempt in $(seq 1 30); do
  if "${p[@]}" exec "$name" systemctl show --property=Version --value >/dev/null 2>&1; then
    ready=true
    break
  fi
  sleep 1
done
if [[ "$ready" != true ]]; then
  "${p[@]}" logs "$name" || true
  echo 'Systemd PID 1 did not become available in the rootless container'
  exit 1
fi
"${p[@]}" exec "$name" systemctl show --property=Version --value
"${p[@]}" exec "$name" systemd-run --wait --collect --property=ProtectSystem=strict /bin/true
echo 'Rootless systemd transient unit succeeded'

if [[ -n "${FP_S45_DEB:-}" ]]; then
  test -f "$FP_S45_DEB"
  "${p[@]}" cp "$FP_S45_DEB" "$name:/tmp/fusionpanel.deb"
  "${p[@]}" exec "$name" dpkg -i /tmp/fusionpanel.deb
  diagnose() {
    "${p[@]}" exec "$name" systemctl status --no-pager --full fusionpanel.service fusionpanel-agent.service fusionpanel-nginx-helper.service || true
    "${p[@]}" exec "$name" journalctl --no-pager -n 80 -u fusionpanel.service -u fusionpanel-agent.service -u fusionpanel-nginx-helper.service || true
  }
  trap 'diagnose; cleanup' EXIT
  check_services() {
    for attempt in $(seq 1 20); do
      if "${p[@]}" exec "$name" systemctl is-active --quiet fusionpanel.service fusionpanel-agent.service fusionpanel-nginx-helper.service; then
        break
      fi
      sleep 1
    done
    "${p[@]}" exec "$name" systemctl is-active --quiet fusionpanel.service
    "${p[@]}" exec "$name" systemctl is-active --quiet fusionpanel-agent.service
    "${p[@]}" exec "$name" systemctl is-active --quiet fusionpanel-nginx-helper.service
    "${p[@]}" exec "$name" /usr/bin/fusionpanel-cli --server http://127.0.0.1:8080 --json health
    "${p[@]}" exec "$name" stat -c '%a %U:%G' /var/lib/fusionpanel /var/log/fusionpanel /etc/fusionpanel
    test "$("${p[@]}" exec "$name" stat -c '%a %U:%G' /var/lib/fusionpanel)" = '700 fusionpanel:fusionpanel'
    test "$("${p[@]}" exec "$name" stat -c '%a %U:%G' /etc/fusionpanel)" = '700 root:root'
    test "$("${p[@]}" exec "$name" stat -c '%a %U:%G' /etc/fusionpanel/fusionpanel.env)" = '600 root:root'
  }
  check_services
  "${p[@]}" exec "$name" systemctl restart fusionpanel-nginx-helper.service fusionpanel.service fusionpanel-agent.service
  check_services
  "${p[@]}" exec "$name" dpkg -i /tmp/fusionpanel.deb
  check_services
  "${p[@]}" exec "$name" dpkg --remove fusionpanel
  "${p[@]}" exec "$name" sh -c 'test ! -x /usr/bin/fusionpanel-api && test -d /var/lib/fusionpanel'
  trap cleanup EXIT
  echo 'PASS real package install, service restart, reinstall and removal in rootless systemd'
fi
