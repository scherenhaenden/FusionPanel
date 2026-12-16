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
  if [[ $result != 0 ]]; then echo "FP_S48_K3S_FAILED phase=$phase exit=$result" >&3; fi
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
/usr/local/bin/k3s server --node-name fp-s48 --node-ip 10.0.2.15 \
  --advertise-address 10.0.2.15 --flannel-backend=host-gw --disable-network-policy \
  --disable=traefik --disable=servicelb --disable=metrics-server --write-kubeconfig-mode=0600 \
  >/tmp/fp-s48-k3s.log 2>&1 &
server_pid=$!
export FP_S48_SERVER_PID=$server_pid
phase=qualification
python3 /mnt/fp-s48/probe.py >&3 2>&1
echo FP_S48_K3S_PASS >&3
