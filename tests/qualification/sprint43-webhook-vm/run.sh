#!/usr/bin/env bash
set -euo pipefail

test "${RUNNER_ENVIRONMENT:-}" = github-hosted
test "$(id -u)" != 0
base="/tmp/fp-s43-webhook-vm-${GITHUB_RUN_ID}-${GITHUB_RUN_ATTEMPT}"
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
CARGO_TARGET_DIR="$base/agent-target" timeout 35m cargo build --locked --manifest-path crates/agent/Cargo.toml --bin fusionpanel-agent --bin fusionpanel-build
cp target/debug/fusionpanel-api target/debug/fusionpanel-cli "$base/payload/"
cp "$base/agent-target/debug/fusionpanel-agent" "$base/agent-target/debug/fusionpanel-build" "$base/payload/"
gcc -O2 -static tests/qualification/sprint43-webhook-vm/service.c -o "$base/payload/service"
cp tests/qualification/sprint43-webhook-vm/guest.py "$base/payload/"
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
trap 'echo FP_S43_VM_FAILED exit=$?' ERR
mkdir -p /mnt/fp
mount -o ro -L FPWEBHOOK /mnt/fp
# All package and account changes occur inside the disposable guest.
export DEBIAN_FRONTEND=noninteractive
apt-get update -qq >/var/log/fp-apt.log 2>&1
apt-get install -y --no-install-recommends podman slirp4netns uidmap fuse-overlayfs git openssl ca-certificates >>/var/log/fp-apt.log 2>&1
useradd --create-home --shell /bin/bash fpbuild
grep -q '^fpbuild:' /etc/subuid || usermod --add-subuids 100000:165535 fpbuild
grep -q '^fpbuild:' /etc/subgid || usermod --add-subgids 100000:165535 fpbuild
install -m 755 /mnt/fp/fusionpanel-build /usr/local/bin/fusionpanel-build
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
printf 'instance-id: fp-s43-%s\nlocal-hostname: fp-s43\n' "$GITHUB_RUN_ID" > "$base/seed/meta-data"
"$iso" -quiet -output "$base/seed.iso" -volid cidata -joliet -rock "$base/seed"
"$iso" -quiet -output "$base/package.iso" -volid FPWEBHOOK -joliet -rock "$base/payload"
bios="$base/root/usr/share/seabios/bios-256k.bin"
test -f "$bios"
set +e
timeout 45m "$qemu" -machine pc,accel=tcg -smp 2 -m 4096 -bios "$bios" \
  -L "$base/root/usr/share/qemu" -drive "file=$base/overlay.qcow2,if=virtio,format=qcow2" \
  -drive "file=$base/seed.iso,if=ide,media=cdrom,readonly=on,index=0" \
  -drive "file=$base/package.iso,if=ide,media=cdrom,readonly=on,index=1" \
  -netdev user,id=net0 -device virtio-net-pci,netdev=net0,romfile= \
  -vga none -display none -serial "file:$base/serial.log" -monitor none -no-reboot
status=$?
set -e
grep -aE 'FP_S43_VM_|Traceback|RuntimeError|cloud-init.*failed' "$base/serial.log" | tail -30 || true
if ! grep -aq 'FP_S43_VM_PASS' "$base/serial.log"; then
  echo "Protected webhook VM did not qualify, QEMU status=$status"
  exit 1
fi
echo 'PASS protected signed webhook to rootless Podman preview, OTLP and cleanup'
