#!/usr/bin/env bash
# Exercise real Debian metadata and signing with a disposable fixture package.
set -euo pipefail
root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)
for tool in dpkg-deb apt-ftparchive gpg gpgv; do
  command -v "$tool" >/dev/null || { echo "BLOCKED: missing $tool" >&2; exit 2; }
done
tmp=$(mktemp -d)
export GNUPGHOME="$tmp/gnupg"
mkdir -m 0700 "$GNUPGHOME"
cleanup() {
  gpgconf --kill gpg-agent 2>/dev/null || true
  rm -rf -- "$tmp"
}
trap cleanup EXIT
mkdir -p "$tmp/payload"/{systemd,packaging,frontend/dist}
for binary in fusionpanel-api fusionpanel-agent fusionpanel-cli fusionpanel-nginx-helper; do
  printf '#!/bin/sh\nexit 0\n' > "$tmp/payload/$binary"
  chmod 0755 "$tmp/payload/$binary"
done
cp "$root"/packaging/systemd/{fusionpanel.service,fusionpanel-agent.service,fusionpanel-nginx-helper.service} "$tmp/payload/systemd/"
cp "$root/packaging/nginx-include.sh" "$tmp/payload/packaging/"
printf '<!doctype html><title>fixture</title>\n' > "$tmp/payload/frontend/dist/index.html"
bash "$root/packaging/build-deb.sh" --payload-dir "$tmp/payload" --output-dir "$tmp/deb" \
  --version 1.2.3 --source-sha "$(printf '%040d' 1)" --source-date-epoch 1700000000
deb="$tmp/deb/fusionpanel_1.2.3_amd64.deb"
gpg --batch --pinentry-mode loopback --passphrase '' --quick-generate-key \
  'FusionPanel isolated fixture <fixture@example.invalid>' ed25519 sign 1d >/dev/null 2>&1
fingerprint=$(gpg --batch --with-colons --list-secret-keys 2>/dev/null | awk -F: '$1=="fpr" {print $10; exit}')
test -n "$fingerprint"
if bash "$root/packaging/build-apt-repo.sh" "$deb" "$tmp/wrong" stable 0000000000000000000000000000000000000000 2>/dev/null; then
  echo 'Unexpectedly accepted a wrong signing fingerprint' >&2
  exit 1
fi
test ! -e "$tmp/wrong"
bash "$root/packaging/build-apt-repo.sh" "$deb" "$tmp/apt" stable "$fingerprint"
gpgv --keyring "$tmp/apt/fusionpanel-archive-keyring.gpg" "$tmp/apt/dists/stable/InRelease"
grep -q '^Package: fusionpanel$' "$tmp/apt/dists/stable/main/binary-amd64/Packages"
cp "$tmp/apt/dists/stable/Release" "$tmp/tampered"
printf '\nchanged\n' >> "$tmp/tampered"
if gpgv --keyring "$tmp/apt/fusionpanel-archive-keyring.gpg" "$tmp/apt/dists/stable/Release.gpg" "$tmp/tampered" 2>/dev/null; then
  echo 'Unexpectedly accepted a modified Release file' >&2
  exit 1
fi
# Use an isolated APT state and a file-only source. No installation or host
# configuration is changed. The actual APT client must authenticate the
# repository and verify the downloaded package against the signed index.
mkdir -p "$tmp/apt-client"/{lists/partial,archives/partial,empty,downloads}
touch "$tmp/apt-client/status"
printf 'deb [arch=amd64 signed-by=%s] file:%s stable main\n' \
  "$tmp/apt/fusionpanel-archive-keyring.gpg" "$tmp/apt" > "$tmp/apt-client/sources.list"
apt_opts=(
  -o "Dir::Etc::main=/dev/null" -o "Dir::Etc::parts=$tmp/apt-client/empty"
  -o "Dir::Etc::sourcelist=$tmp/apt-client/sources.list"
  -o "Dir::Etc::sourceparts=$tmp/apt-client/empty"
  -o "Dir::State::status=$tmp/apt-client/status"
  -o "Dir::State::lists=$tmp/apt-client/lists"
  -o "Dir::Cache::archives=$tmp/apt-client/archives"
  -o "APT::Sandbox::User=$(id -un)" -o "APT::Update::Error-Mode=any"
  -o "Acquire::Languages=none"
)
apt-get "${apt_opts[@]}" update
(
  cd "$tmp/apt-client/downloads"
  apt-get "${apt_opts[@]}" download fusionpanel
  cmp "$deb" fusionpanel_1.2.3_amd64.deb
  rm -- fusionpanel_1.2.3_amd64.deb
  printf x >> "$tmp/apt/pool/main/f/fusionpanel/fusionpanel_1.2.3_amd64.deb"
  if apt-get "${apt_opts[@]}" download fusionpanel; then
    echo 'APT unexpectedly accepted a modified package' >&2
    exit 1
  fi
)
echo 'PASS: signed APT metadata, client download, fingerprint and tamper rejection'
