#!/usr/bin/env bash
# Build a signed, relocatable APT repository. Never publishes or modifies a host.
set -euo pipefail

[[ $# == 4 ]] || { echo "Usage: $0 PACKAGE.deb NEW_OUTPUT_DIR SUITE SIGNING_FINGERPRINT" >&2; exit 2; }
deb=$1
output=$2
suite=$3
fingerprint=${4^^}
[[ -f "$deb" && ! -L "$deb" && "$suite" =~ ^[a-z][a-z0-9-]{0,31}$ ]] || exit 2
[[ "$fingerprint" =~ ^([A-F0-9]{40}|[A-F0-9]{64})$ ]] || exit 2
[[ ! -e "$output" && ! -L "$output" && -d "$(dirname -- "$output")" ]] || {
    echo "Output must be a new directory" >&2; exit 2;
}
for tool in dpkg-deb apt-ftparchive gpg gpgv gzip; do
    command -v "$tool" >/dev/null || { echo "Missing $tool" >&2; exit 1; }
done
: "${GNUPGHOME:?Provide an isolated signing keyring}"
[[ $(dpkg-deb -f "$deb" Package) == fusionpanel && $(dpkg-deb -f "$deb" Architecture) == amd64 ]] || {
    echo "Expected a fusionpanel amd64 package" >&2; exit 1;
}
version=$(dpkg-deb -f "$deb" Version)
[[ "$version" =~ ^[0-9][A-Za-z0-9.+~:-]*$ ]] || { echo "Invalid package version" >&2; exit 1; }
actual=$(gpg --batch --with-colons --list-secret-keys "$fingerprint" |
    awk -F: '$1=="fpr" { print $10; exit }')
[[ "$actual" == "$fingerprint" ]] || { echo "Signing fingerprint mismatch" >&2; exit 1; }

output_parent=$(cd -- "$(dirname -- "$output")" && pwd)
output="$output_parent/$(basename -- "$output")"
stage=$(mktemp -d "$(dirname -- "$output")/.fusionpanel-apt.XXXXXXXX")
trap 'rm -rf -- "$stage"' EXIT
pool="pool/main/f/fusionpanel"
index="dists/$suite/main/binary-amd64"
mkdir -p "$stage/$pool" "$stage/$index"
install -m 0644 "$deb" "$stage/$pool/fusionpanel_${version}_amd64.deb"
(
    cd "$stage"
    apt-ftparchive packages "$pool" > "$index/Packages"
    gzip -n -9 -c "$index/Packages" > "$index/Packages.gz"
)
release=$(mktemp "$(dirname -- "$output")/.fusionpanel-release.XXXXXXXX")
trap 'rm -rf -- "$stage"; rm -f -- "$release"' EXIT
(
    cd "$stage"
    apt-ftparchive \
      -o APT::FTPArchive::Release::Origin=FusionPanel \
      -o APT::FTPArchive::Release::Label=FusionPanel \
      -o "APT::FTPArchive::Release::Suite=$suite" \
      -o "APT::FTPArchive::Release::Codename=$suite" \
      -o APT::FTPArchive::Release::Architectures=amd64 \
      -o APT::FTPArchive::Release::Components=main \
      -o "APT::FTPArchive::Release::Valid-Until=$(date -u -d '+30 days' -R)" \
      release "dists/$suite" > "$release"
)
install -m 0644 "$release" "$stage/dists/$suite/Release"
# Passphrases are supplied through a private file descriptor, never argv.
gpg_args=(--batch --yes --pinentry-mode loopback --passphrase-fd 3 --local-user "$fingerprint" --armor)
gpg "${gpg_args[@]}" --detach-sign --output "$stage/dists/$suite/Release.gpg" \
    "$stage/dists/$suite/Release" 3<<< "${FUSIONPANEL_APT_KEY_PASSPHRASE:-}"
gpg "${gpg_args[@]}" --clearsign --output "$stage/dists/$suite/InRelease" \
    "$stage/dists/$suite/Release" 3<<< "${FUSIONPANEL_APT_KEY_PASSPHRASE:-}"
gpg --batch --export "$fingerprint" > "$stage/fusionpanel-archive-keyring.gpg"
gpgv --keyring "$stage/fusionpanel-archive-keyring.gpg" \
    "$stage/dists/$suite/Release.gpg" "$stage/dists/$suite/Release"
gpgv --keyring "$stage/fusionpanel-archive-keyring.gpg" "$stage/dists/$suite/InRelease"
chmod -R a+rX "$stage"
mv -T -- "$stage" "$output"
rm -f -- "$release"
trap - EXIT
