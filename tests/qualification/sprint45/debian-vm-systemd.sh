#!/usr/bin/env bash
set -euo pipefail

test "${RUNNER_ENVIRONMENT:-}" = github-hosted
test "$(id -u)" != 0
base="/tmp/fp-s45-debian-vm-${GITHUB_RUN_ID}-${GITHUB_RUN_ATTEMPT}"
test ! -e "$base"
df -h / /tmp
test "$(df -Pk /tmp | awk 'NR==2 {print $4}')" -ge 12582912
mkdir -p "$base"/{archives/partial,lists/partial,root,seed,payload}
cleanup() {
  if [[ -d "$base/gnupg" ]]; then GNUPGHOME="$base/gnupg" gpgconf --kill gpg-agent >/dev/null 2>&1 || true; fi
  if [[ "$base" == /tmp/fp-s45-debian-vm-"${GITHUB_RUN_ID}"-"${GITHUB_RUN_ATTEMPT}" && ! -L "$base" ]]; then
    rm -rf -- "$base"
  fi
}
trap cleanup EXIT
apt_options=(-o "Dir::State::lists=$base/lists" -o "Dir::Cache::archives=$base/archives" -o Debug::NoLocking=1 -o "APT::Sandbox::User=$(id -un)" -o Dir::Cache::pkgcache= -o Dir::Cache::srcpkgcache=)
apt-get "${apt_options[@]}" update
apt-get --download-only "${apt_options[@]}" -y --no-install-recommends install --reinstall qemu-system-x86 qemu-system-common qemu-system-data qemu-utils seabios genisoimage apt-utils
for deb in "$base"/archives/*.deb; do dpkg-deb -x "$deb" "$base/root"; done
export LD_LIBRARY_PATH="$base/root/usr/lib/x86_64-linux-gnu:$base/root/lib/x86_64-linux-gnu"
export QEMU_MODULE_DIR="$base/root/usr/lib/x86_64-linux-gnu/qemu"
qemu="$base/root/usr/bin/qemu-system-x86_64"
img="$base/root/usr/bin/qemu-img"
iso="$base/root/usr/bin/genisoimage"
"$qemu" --version
"$img" --version
# Keep the extracted QEMU libraries out of the Rust and Node build environment.
env -u LD_LIBRARY_PATH -u QEMU_MODULE_DIR timeout 45m bash tests/qualification/sprint45/build-user-package.sh "$base/build"
deb=$(find "$base/build/out" -maxdepth 1 -name '*.deb' -print -quit)
test -n "$deb"
# Build the actual signed APT repository with an ephemeral, task-local key.
# The guest receives only its public key and repository.
export GNUPGHOME="$base/gnupg"
mkdir -m 700 "$GNUPGHOME"
gpg --batch --pinentry-mode loopback --passphrase '' --quick-generate-key \
  'FusionPanel disposable VM <fixture@example.invalid>' ed25519 sign 1d >/dev/null 2>&1
fingerprint=$(gpg --batch --with-colons --list-secret-keys 2>/dev/null | awk -F: '$1=="fpr" {print $10; exit}')
test -n "$fingerprint"
env -u LD_LIBRARY_PATH -u QEMU_MODULE_DIR PATH="$base/root/usr/bin:$PATH" \
  bash packaging/build-apt-repo.sh "$deb" "$base/payload/repo" stable "$fingerprint"
gpgconf --kill gpg-agent
test ! -e "$base/payload/gnupg"

# Pin the official Debian Bookworm image and its published SHA-512.
release=20261209-2687
image="debian-12-genericcloud-amd64-${release}.qcow2"
expected=b2d62a18c4b9101f7c554b23488933d8bd7dffcfc5c0da3126b541601381bab4cd63fd12c75b25dd1cd3fbbcc43a98f796815daedd8f0e73c96e504c047292ab
url="https://cloud.debian.org/images/cloud/bookworm/${release}"
curl --fail --location --retry 3 --max-time 600 "$url/$image" -o "$base/$image"
(cd "$base"; printf '%s  %s\n' "$expected" "$image" | sha512sum --check --strict)
"$img" create -f qcow2 -F qcow2 -b "$base/$image" "$base/overlay.qcow2"
cat > "$base/qualify" <<'GUEST'
#!/bin/bash
set -euo pipefail
exec 3>/dev/ttyS0
failed() {
  code=$?
  echo "FP_S45_DEBIAN_VM_FAILED exit=$code" >&3
  systemctl status --no-pager --full fusionpanel.service fusionpanel-agent.service fusionpanel-nginx-helper.service >&3 2>&1 || true
  exit "$code"
}
trap failed ERR
# Qualification runs only inside the disposable Debian guest, with no NIC.
. /etc/os-release
test "$ID" = debian
test "$VERSION_ID" = 12
test "$(dpkg --print-architecture)" = amd64
for dependency in ca-certificates libc6 openssl passwd systemd; do
  test "$(dpkg-query -W -f='${Status}' "$dependency")" = 'install ok installed'
done
mkdir -p /mnt/fp
mount -o ro -L FUSIONPKG /mnt/fp
# Restrict APT to the signed, read-only fixture repository. No network is present.
mkdir -p /tmp/fp-apt/{lists/partial,archives/partial,empty,log}
printf 'deb [arch=amd64 signed-by=/mnt/fp/repo/fusionpanel-archive-keyring.gpg] file:/mnt/fp/repo stable main\n' > /tmp/fp-apt/sources.list
apt_opts=(-o Dir::Etc::main=/dev/null -o "Dir::Etc::parts=/tmp/fp-apt/empty"
  -o "Dir::Etc::sourcelist=/tmp/fp-apt/sources.list" -o "Dir::Etc::sourceparts=/tmp/fp-apt/empty"
  -o "Dir::Etc::trusted=/dev/null" -o "Dir::Etc::trustedparts=/tmp/fp-apt/empty"
  -o "Dir::State::lists=/tmp/fp-apt/lists" -o "Dir::Cache::archives=/tmp/fp-apt/archives"
  -o Dir::Cache::pkgcache= -o Dir::Cache::srcpkgcache= -o "Dir::Log=/tmp/fp-apt/log"
  -o APT::Update::Error-Mode=any -o Acquire::Languages=none
  -o Acquire::AllowInsecureRepositories=false -o Acquire::AllowDowngradeToInsecureRepositories=false)
apt-get "${apt_opts[@]}" update >&3 2>&1
apt-get "${apt_opts[@]}" -y --no-install-recommends install fusionpanel >&3 2>&1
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
apt-get "${apt_opts[@]}" -y --reinstall --no-install-recommends install fusionpanel >&3 2>&1
check
dpkg --remove fusionpanel >&3 2>&1
test ! -x /usr/bin/fusionpanel-api
test -d /var/lib/fusionpanel
echo FP_S45_DEBIAN_VM_PASS >&3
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
printf 'instance-id: fp-s45-%s\nlocal-hostname: fp-s45-debian\n' "$GITHUB_RUN_ID" > "$base/seed/meta-data"
"$iso" -quiet -output "$base/seed.iso" -volid cidata -joliet -rock "$base/seed"
"$iso" -quiet -output "$base/package.iso" -volid FUSIONPKG -joliet -rock "$base/payload"
bios="$base/root/usr/share/seabios/bios-256k.bin"
test -f "$bios"
set +e
timeout 30m "$qemu" -machine pc,accel=tcg -smp 2 -m 2048 -bios "$bios" \
  -L "$base/root/usr/share/qemu" -drive "file=$base/overlay.qcow2,if=virtio,format=qcow2" \
  -drive "file=$base/seed.iso,if=ide,media=cdrom,readonly=on,index=0" \
  -drive "file=$base/package.iso,if=ide,media=cdrom,readonly=on,index=1" \
  -nic none -vga none -display none -serial "file:$base/serial.log" -monitor none -no-reboot
status=$?
set -e
grep -aE 'FP_S45_DEBIAN_VM_|fusionpanel|fp-qualify|cloud-init|Cloud-init|DataSource|Traceback' "$base/serial.log" | tail -100 || true
if [ "$status" -ne 0 ] || ! grep -aq 'FP_S45_DEBIAN_VM_PASS' "$base/serial.log"; then
  tail -30 "$base/serial.log"
  echo "VM did not qualify, QEMU status=$status"
  exit 1
fi
echo 'PASS Debian Bookworm VM signed APT package install, systemd services, CLI, restart, reinstall and removal'
