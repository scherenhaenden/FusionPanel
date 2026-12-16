#!/usr/bin/env bash
set -euo pipefail
[[ ${GITHUB_ACTIONS:-} == true && ${RUNNER_ENVIRONMENT:-} == github-hosted && $(id -u) != 0 ]] || {
  echo 'Requires an unprivileged GitHub-hosted runner' >&2
  exit 1
}
[[ $(uname -m) == x86_64 && ${GITHUB_RUN_ID:-} =~ ^[0-9]+$ && ${GITHUB_RUN_ATTEMPT:-} =~ ^[0-9]+$ ]]
scratch="/tmp/fp-s48-k3s-vm-${GITHUB_RUN_ID}-${GITHUB_RUN_ATTEMPT}"
test ! -e "$scratch"
df -h / /tmp
test "$(df -Pk /tmp | awk 'NR==2 {print $4}')" -ge 12582912
mkdir -p "$scratch"/{archives/partial,lists/partial,root,seed,payload}
cleanup() {
  result=$?
  trap - EXIT
  if [[ "$scratch" == "/tmp/fp-s48-k3s-vm-${GITHUB_RUN_ID}-${GITHUB_RUN_ATTEMPT}" && ! -L "$scratch" ]]; then
    rm -rf -- "$scratch" || result=1
  fi
  df -h /tmp
  exit "$result"
}
trap cleanup EXIT
apt_options=(-o "Dir::State::lists=$scratch/lists" -o "Dir::Cache::archives=$scratch/archives" -o Debug::NoLocking=1 -o "APT::Sandbox::User=$(id -un)" -o Dir::Cache::pkgcache= -o Dir::Cache::srcpkgcache=)
apt-get "${apt_options[@]}" update
apt-get --download-only "${apt_options[@]}" -y --no-install-recommends install --reinstall \
  qemu-system-x86 qemu-system-common qemu-system-data qemu-utils seabios genisoimage busybox-static
for deb in "$scratch"/archives/*.deb; do dpkg-deb -x "$deb" "$scratch/root"; done
busybox=$(find "$scratch/root" -type f -name busybox -print -quit)
test -n "$busybox"
install -m 755 "$busybox" "$scratch/payload/busybox"
export CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
export CARGO_TARGET_DIR="$scratch/cargo" CARGO_HOME="$scratch/cargo-home"
timeout 40m cargo build --locked -p fusionpanel-api -p fusionpanel-cli
install -m 755 "$CARGO_TARGET_DIR/debug/fusionpanel-api" "$scratch/payload/fusionpanel-api"
install -m 755 "$CARGO_TARGET_DIR/debug/fusionpanel-cli" "$scratch/payload/fusionpanel-cli"
cp tests/e2e/sprint48-k3s-vm/{guest.sh,probe.py} "$scratch/payload/"

debian_release=20261209-2687
debian_image="debian-12-genericcloud-amd64-${debian_release}.qcow2"
debian_sha=b2d62a18c4b9101f7c554b23488933d8bd7dffcfc5c0da3126b541601381bab4cd63fd12c75b25dd1cd3fbbcc43a98f796815daedd8f0e73c96e504c047292ab
curl -fsSL --retry 3 --max-time 600 "https://cloud.debian.org/images/cloud/bookworm/${debian_release}/$debian_image" -o "$scratch/$debian_image"
printf '%s  %s\n' "$debian_sha" "$scratch/$debian_image" | sha512sum -c
k3s_release='v1.32.0+k3s1'
release_url="https://github.com/k3s-io/k3s/releases/download/${k3s_release}"
curl -fsSL --retry 3 --max-time 600 "$release_url/k3s" -o "$scratch/payload/k3s"
curl -fsSL --retry 3 --max-time 600 "$release_url/k3s-airgap-images-amd64.tar.gz" -o "$scratch/payload/k3s-airgap-images-amd64.tar.gz"
printf '%s  %s\n' c8b43f1e3e42d39386da625125bf2820f897ba068e86d7104ef06441240aaf52 "$scratch/payload/k3s" | sha256sum -c
printf '%s  %s\n' 30d607734c9410404cdf4d7194ff68e5cb0ee23ee5a230f65d24ada01c1dcd06 "$scratch/payload/k3s-airgap-images-amd64.tar.gz" | sha256sum -c
export LD_LIBRARY_PATH="$scratch/root/usr/lib/x86_64-linux-gnu:$scratch/root/lib/x86_64-linux-gnu"
export QEMU_MODULE_DIR="$scratch/root/usr/lib/x86_64-linux-gnu/qemu"
qemu="$scratch/root/usr/bin/qemu-system-x86_64"
img="$scratch/root/usr/bin/qemu-img"
iso="$scratch/root/usr/bin/genisoimage"
"$img" create -f qcow2 -F qcow2 -b "$scratch/$debian_image" "$scratch/overlay.qcow2"
"$img" resize "$scratch/overlay.qcow2" 12G
cat > "$scratch/seed/user-data" <<'CLOUD'
#cloud-config
package_update: false
package_upgrade: false
runcmd:
  - [mkdir, -p, /mnt/fp-s48]
  - [mount, -o, ro, -L, FPS48PAYLOAD, /mnt/fp-s48]
  - [touch, /run/fp-s48-vm-fixture]
  - [bash, /mnt/fp-s48/guest.sh]
power_state:
  mode: poweroff
  timeout: 30
CLOUD
printf 'instance-id: fp-s48-%s\nlocal-hostname: fp-s48\n' "$GITHUB_RUN_ID" > "$scratch/seed/meta-data"
"$iso" -quiet -output "$scratch/seed.iso" -volid cidata -joliet -rock "$scratch/seed"
"$iso" -quiet -iso-level 3 -output "$scratch/payload.iso" -volid FPS48PAYLOAD -joliet -rock "$scratch/payload"
bios="$scratch/root/usr/share/seabios/bios-256k.bin"
test -f "$bios"
# Do not start a VM if the hosted runner lacks memory headroom.
test "$(awk '/MemAvailable:/ {print $2}' /proc/meminfo)" -ge 5242880
set +e
timeout 60m "$qemu" -machine pc,accel=tcg -smp 2 -m 4096 -bios "$bios" \
  -L "$scratch/root/usr/share/qemu" -drive "file=$scratch/overlay.qcow2,if=virtio,format=qcow2" \
  -drive "file=$scratch/seed.iso,if=ide,media=cdrom,readonly=on,index=0" \
  -drive "file=$scratch/payload.iso,if=ide,media=cdrom,readonly=on,index=1" \
  -netdev user,id=fixture-net,restrict=on -device virtio-net-pci,netdev=fixture-net,mac=52:54:00:48:00:01,romfile= \
  -vga none -display none \
  -serial "file:$scratch/serial.log" -monitor none -no-reboot
status=$?
set -e
grep -a 'FP_S48_K3S_' "$scratch/serial.log" | tail -50 || true
if [[ $status != 0 ]] || ! grep -aq 'FP_S48_K3S_PASS' "$scratch/serial.log"; then
  echo "K3s VM did not qualify, QEMU status=$status" >&2
  exit 1
fi
echo 'PASS isolated K3s API deploy, scale, live pod logs and delete'
