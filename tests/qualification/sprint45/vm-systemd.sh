#!/usr/bin/env bash
set -euo pipefail

test "${RUNNER_ENVIRONMENT:-}" = github-hosted
test "$(id -u)" != 0
base="/tmp/fp-s45-vm-${GITHUB_RUN_ID}-${GITHUB_RUN_ATTEMPT}"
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
timeout 45m bash tests/qualification/sprint45/build-user-package.sh "$base/build"
deb=$(find "$base/build/out" -maxdepth 1 -name '*.deb' -print -quit)
test -n "$deb"
cp "$deb" "$base/payload/fusionpanel.deb"

url=https://cloud-images.ubuntu.com/releases/noble/release
image=ubuntu-24.04-server-cloudimg-amd64.img
curl --fail --location --retry 3 "$url/SHA256SUMS" -o "$base/SHA256SUMS"
curl --fail --location --retry 3 "$url/$image" -o "$base/$image"
(cd "$base"; awk -v file="$image" '$2 == file || $2 == "*" file' SHA256SUMS | sha256sum --check --strict)
"$img" create -f qcow2 -F qcow2 -b "$base/$image" "$base/overlay.qcow2"
cat > "$base/qualify" <<'GUEST'
#!/bin/bash
set -euo pipefail
exec 3>/dev/ttyS0
failed() {
  code=$?
  echo "FP_S45_VM_FAILED exit=$code" >&3
  systemctl status --no-pager --full fusionpanel.service fusionpanel-agent.service fusionpanel-nginx-helper.service >&3 2>&1 || true
  exit "$code"
}
trap failed ERR
mkdir -p /mnt/fp
mount -o ro -L FUSIONPKG /mnt/fp
dpkg -i /mnt/fp/fusionpanel.deb >&3 2>&1
check() {
  for unit in fusionpanel.service fusionpanel-agent.service fusionpanel-nginx-helper.service; do
    systemctl is-active --quiet "$unit"
  done
  # Service activation precedes the API listener becoming ready.
  local ready=0
  for attempt in $(seq 1 90); do
    if /usr/bin/fusionpanel-cli --server http://127.0.0.1:8080 --json health >/tmp/fp-health.json 2>/dev/null; then
      ready=1
      break
    fi
    sleep 1
  done
  test "$ready" = 1
  cat /tmp/fp-health.json >&3
  test "$(stat -c '%a %U:%G' /var/lib/fusionpanel)" = '700 fusionpanel:fusionpanel'
  test "$(stat -c '%a %U:%G' /etc/fusionpanel/fusionpanel.env)" = '600 root:root'
}
check
systemctl restart fusionpanel-nginx-helper.service fusionpanel.service fusionpanel-agent.service
check
dpkg -i /mnt/fp/fusionpanel.deb >&3 2>&1
check
dpkg --remove fusionpanel >&3 2>&1
test ! -x /usr/bin/fusionpanel-api
test -d /var/lib/fusionpanel
echo FP_S45_VM_PASS >&3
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
printf 'instance-id: fp-s45-%s\nlocal-hostname: fp-s45\n' "$GITHUB_RUN_ID" > "$base/seed/meta-data"
"$iso" -quiet -output "$base/seed.iso" -volid cidata -joliet -rock "$base/seed"
"$iso" -quiet -output "$base/package.iso" -volid FUSIONPKG -joliet -rock "$base/payload"
bios="$base/root/usr/share/seabios/bios-256k.bin"
test -f "$bios"
set +e
timeout 25m "$qemu" -machine pc,accel=tcg -smp 2 -m 2048 -bios "$bios" \
  -L "$base/root/usr/share/qemu" -drive "file=$base/overlay.qcow2,if=virtio,format=qcow2" \
  -drive "file=$base/seed.iso,if=ide,media=cdrom,readonly=on,index=0" \
  -drive "file=$base/package.iso,if=ide,media=cdrom,readonly=on,index=1" \
  -nic none -vga none -display none -serial "file:$base/serial.log" -monitor none -no-reboot
status=$?
set -e
grep -aE 'FP_S45_VM_|fusionpanel|fp-qualify|cloud-init|Cloud-init|DataSource|Traceback' "$base/serial.log" | tail -100 || true
if ! grep -aq 'FP_S45_VM_PASS' "$base/serial.log"; then
  tail -30 "$base/serial.log"
  echo "VM did not qualify, QEMU status=$status"
  exit 1
fi
echo 'PASS Ubuntu VM package install, systemd services, CLI, restart, reinstall and removal'
