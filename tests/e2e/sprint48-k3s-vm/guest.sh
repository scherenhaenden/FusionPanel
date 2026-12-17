#!/usr/bin/env bash
set -euo pipefail
# All privileged operations below are confined to the disposable QEMU guest.
test -f /run/fp-s48-vm-fixture
test "$(id -u)" = 0
test "$(cat /sys/class/dmi/id/sys_vendor)" = QEMU
. /etc/os-release
test "$ID" = debian
test "$VERSION_ID" = 12
exec 3>/dev/ttyS0
phase=setup
cleanup() {
  result=$?
  if [[ $result != 0 ]]; then
    echo "FP_S48_K3S_FAILED phase=$phase exit=$result" >&3
    if [[ -f /tmp/fp-s48-k3s.log ]]; then
      python3 - >&3 <<'PYLOG'
from pathlib import Path
import re
with Path("/tmp/fp-s48-k3s.log").open("rb") as log:
    log.seek(0, 2)
    log.seek(max(0, log.tell() - 65536))
    lines = log.read(65536).decode(errors="replace").splitlines()[-60:]
for line in lines:
    if re.search(r"token|password|secret|credential|authorization|private.?key|kubeconfig|certificate", line, re.I):
        continue
    line = re.sub(r"[A-Za-z0-9_+/=-]{32,}", "[redacted]", line)
    print("FP_S48_K3S_DIAG " + line[:400], flush=True)
PYLOG
    fi
    if [[ -n ${server_pid:-} ]] && ! kill -0 "$server_pid" 2>/dev/null; then
      set +e
      wait "$server_pid"
      echo "FP_S48_K3S_SERVER_EXIT=$?" >&3
      set -e
    fi
  fi
  if [[ -n ${server_pid:-} ]]; then kill "$server_pid" 2>/dev/null || true; fi
}
trap cleanup EXIT
echo FP_S48_K3S_GUEST_START >&3
mkdir -p /etc/fp-s48 /var/lib/rancher/k3s/agent/images
chmod 700 /etc/fp-s48
install -m 755 /mnt/fp-s48/k3s /usr/local/bin/k3s
ln -s /usr/local/bin/k3s /usr/bin/kubectl
cp /mnt/fp-s48/k3s-airgap-images-amd64.tar.gz /var/lib/rancher/k3s/agent/images/
phase=k3s
iface=
for address in /sys/class/net/*/address; do
  if [[ $(cat "$address") == 52:54:00:48:00:01 ]]; then
    test -z "$iface"
    iface=$(basename "$(dirname "$address")")
  fi
done
test -n "$iface"
/usr/local/bin/k3s server --node-name fp-s48 --node-ip 10.0.2.15 \
  --advertise-address 10.0.2.15 --flannel-backend=host-gw --flannel-iface "$iface" --disable-network-policy \
  --disable=traefik --disable=servicelb --disable=metrics-server --write-kubeconfig-mode=0600 \
  >/tmp/fp-s48-k3s.log 2>&1 &
server_pid=$!
export FP_S48_SERVER_PID=$server_pid
phase=qualification
python3 /mnt/fp-s48/probe.py >&3 2>&1
echo FP_S48_K3S_PASS >&3
