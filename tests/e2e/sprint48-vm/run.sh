#!/usr/bin/env bash
set -euo pipefail

test "${RUNNER_ENVIRONMENT:-}" = github-hosted
test "$(id -u)" != 0
base="/tmp/fp-s48-vm-${GITHUB_RUN_ID}-${GITHUB_RUN_ATTEMPT}"
test ! -e "$base"
df -h / /tmp
test "$(df -Pk /tmp | awk 'NR==2 {print $4}')" -ge 12582912
mkdir -p "$base"/{archives/partial,lists/partial,root,seed,payload}
apt_options=(-o "Dir::State::lists=$base/lists" -o "Dir::Cache::archives=$base/archives" -o Debug::NoLocking=1 -o "APT::Sandbox::User=$(id -un)" -o Dir::Cache::pkgcache= -o Dir::Cache::srcpkgcache=)
apt-get "${apt_options[@]}" update
apt-get --download-only "${apt_options[@]}" -y --no-install-recommends install qemu-system-x86 qemu-utils genisoimage
for deb in "$base"/archives/*.deb; do dpkg-deb -x "$deb" "$base/root"; done
export LD_LIBRARY_PATH="$base/root/usr/lib/x86_64-linux-gnu:$base/root/lib/x86_64-linux-gnu"
export QEMU_MODULE_DIR="$base/root/usr/lib/x86_64-linux-gnu/qemu"
qemu="$base/root/usr/bin/qemu-system-x86_64"
img="$base/root/usr/bin/qemu-img"
iso="$base/root/usr/bin/genisoimage"
"$qemu" --version
"$img" --version

timeout 40m cargo build --locked -p fusionpanel-api -p fusionpanel-cli
cp target/debug/fusionpanel-api target/debug/fusionpanel-cli "$base/payload/"
gcc -O2 -static tests/e2e/sprint48-vm/workload.c -o "$base/workload"
python3 tests/e2e/sprint48-vm/make-image.py "$base/workload" "$base/payload/workload.tar"
cp tests/e2e/sprint48-vm/guest.py "$base/payload/guest.py"

release='https://github.com/k3s-io/k3s/releases/download/v1.32.0%2Bk3s1'
for asset in k3s k3s-airgap-images-amd64.tar.gz sha256sum-amd64.txt; do
  curl -fsSL --retry 3 --max-time 300 "$release/$asset" -o "$base/payload/$asset"
done
(cd "$base/payload"; grep -E '  (k3s|k3s-airgap-images-amd64.tar.gz)$' sha256sum-amd64.txt | sha256sum --check --strict)
test "$(grep -Ec '  (k3s|k3s-airgap-images-amd64.tar.gz)$' "$base/payload/sha256sum-amd64.txt")" = 2
url=https://cloud-images.ubuntu.com/releases/noble/release
image=ubuntu-24.04-server-cloudimg-amd64.img
curl -fsSL --retry 3 "$url/SHA256SUMS" -o "$base/SHA256SUMS"
curl -fsSL --retry 3 "$url/$image" -o "$base/$image"
(cd "$base"; awk -v file="$image" '$2 == file || $2 == "*" file' SHA256SUMS | sha256sum --check --strict)
"$img" create -f qcow2 -F qcow2 -b "$base/$image" "$base/overlay.qcow2"
cat > "$base/qualify" <<'GUEST'
#!/bin/bash
set -euo pipefail
exec >/dev/ttyS0 2>&1
trap 'echo FP_S48_K3S_FAILED exit=$?' ERR
mkdir -p /mnt/fp
mount -o ro -L FPK3S /mnt/fp
install -m 755 /mnt/fp/k3s /usr/local/bin/k3s
ln -s /usr/local/bin/k3s /usr/bin/kubectl
mkdir -p /var/lib/rancher/k3s/agent/images
cp /mnt/fp/k3s-airgap-images-amd64.tar.gz /var/lib/rancher/k3s/agent/images/
GOMAXPROCS=2 nohup /usr/local/bin/k3s server --disable traefik --disable servicelb \
  --disable metrics-server --disable-network-policy --write-kubeconfig-mode=0600 \
  >/var/log/fp-k3s.log 2>&1 &
python3 /mnt/fp/guest.py
GUEST
{
  echo '#cloud-config'
  echo 'package_update: false'
  echo 'package_upgrade: false'
  echo 'write_files:'
  echo '  - path: /usr/local/sbin/fp-qualify'
  echo '    permissions: "0700"'
  echo '    encoding: b64'
  echo "    content: $(base64 -w0 "$base/qualify")"
  echo 'runcmd:'
  echo '  - [/usr/local/sbin/fp-qualify]'
  echo 'power_state:'
  echo '  mode: poweroff'
  echo '  timeout: 30'
} > "$base/seed/user-data"
printf 'instance-id: fp-s48-%s\nlocal-hostname: fp-s48\n' "$GITHUB_RUN_ID" > "$base/seed/meta-data"
"$iso" -quiet -output "$base/seed.iso" -volid cidata -joliet -rock "$base/seed"
"$iso" -quiet -output "$base/package.iso" -volid FPK3S -joliet -rock "$base/payload"
bios="$base/root/usr/share/seabios/bios-256k.bin"
test -f "$bios"
set +e
timeout 45m "$qemu" -machine pc,accel=tcg -smp 2 -m 4096 -bios "$bios" \
  -L "$base/root/usr/share/qemu" -drive "file=$base/overlay.qcow2,if=virtio,format=qcow2" \
  -drive "file=$base/seed.iso,if=ide,media=cdrom,readonly=on,index=0" \
  -drive "file=$base/package.iso,if=ide,media=cdrom,readonly=on,index=1" \
  -netdev user,id=net0,restrict=on -device virtio-net-pci,netdev=net0,romfile= \
  -vga none -display none -serial "file:$base/serial.log" -monitor none -no-reboot
status=$?
set -e
grep -aE 'FP_S48_K3S_|Traceback|RuntimeError|cloud-init.*failed' "$base/serial.log" | tail -30 || true
if ! grep -aq 'FP_S48_K3S_PASS' "$base/serial.log"; then
  echo "K3s VM did not qualify, QEMU status=$status"
  exit 1
fi
echo 'PASS isolated K3s workload deployment, logs, scaling and deletion'
