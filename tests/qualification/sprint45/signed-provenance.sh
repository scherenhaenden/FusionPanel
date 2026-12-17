#!/usr/bin/env bash
# Run only in the hosted disposable qualification job.
set -euo pipefail
umask 077
base=${FP_S45_DIR:?private scratch directory}
test "$GITHUB_ACTIONS" = true
test "$RUNNER_ENVIRONMENT" = github-hosted
test "$(id -u)" -ne 0
test "$(git rev-parse HEAD)" = "${FP_S45_EXPECTED_SHA:?}"
test -z "$(git status --porcelain)"
for tool in gpg gpgv gpgconf dpkg-deb apt-get python3 sha256sum; do
  command -v "$tool" >/dev/null || { echo "BLOCKED: missing $tool" >&2; exit 2; }
done
mkdir -p "$base/tools" "$base/gnupg" "$base/tmp"
export TMPDIR="$base/tmp"
chmod 700 "$base/gnupg"
export GNUPGHOME="$base/gnupg"
cleanup() {
  gpgconf --kill gpg-agent >/dev/null 2>&1 || true
}
trap cleanup EXIT
if ! command -v apt-ftparchive >/dev/null; then
  (
    cd "$base/tools"
    apt-get download apt-utils
    shopt -s nullglob
    packages=(*.deb)
    test "${#packages[@]}" -eq 1
    dpkg-deb --extract "${packages[0]}" extracted
  )
  export PATH="$base/tools/extracted/usr/bin:$PATH"
fi
command -v apt-ftparchive >/dev/null
apt-ftparchive --version
bash tests/qualification/sprint45/build-user-package.sh "$base"
test -z "$(git status --porcelain)"
shopt -s nullglob
packages=("$base"/out/*.deb)
test "${#packages[@]}" -eq 1
deb=${packages[0]}
source_sha=$(git rev-parse HEAD)
invocation="https://github.com/scherenhaenden/FusionPanel/actions/runs/${GITHUB_RUN_ID:?}"
gpg --batch --pinentry-mode loopback --passphrase '' --quick-generate-key \
  'FusionPanel ephemeral qualification <fixture@example.invalid>' ed25519 sign 1d >/dev/null 2>&1
fingerprint=$(gpg --batch --with-colons --list-secret-keys 2>/dev/null | awk -F: '$1=="fpr" {print $10; exit}')
test -n "$fingerprint"
gpg --batch --export "$fingerprint" > "$base/trusted.gpg"
bash packaging/build-apt-repo.sh "$deb" "$base/repo" stable "$fingerprint"
gpgv --keyring "$base/trusted.gpg" "$base/repo/dists/stable/InRelease"
gpgv --keyring "$base/trusted.gpg" "$base/repo/dists/stable/Release.gpg" "$base/repo/dists/stable/Release"

client="$base/client"
mkdir -p "$client"/{lists/partial,archives/partial,empty,downloads,tampered-lists/partial,log}
touch "$client/status" "$client/extended_states"
printf 'deb [arch=amd64 signed-by=%s] file:%s stable main\n' \
  "$base/trusted.gpg" "$base/repo" > "$client/sources.list"
opts=(
  -o "Dir::Etc::main=/dev/null" -o "Dir::Etc::parts=$client/empty"
  -o "Dir::Etc::sourcelist=$client/sources.list" -o "Dir::Etc::sourceparts=$client/empty"
  -o "Dir::Etc::trusted=/dev/null" -o "Dir::Etc::trustedparts=$client/empty"
  -o "Dir::State::status=$client/status" -o "Dir::State::extended_states=$client/extended_states"
  -o "Dir::State::lists=$client/lists" -o "Dir::Cache::archives=$client/archives"
  -o "Dir::Cache::pkgcache=" -o "Dir::Cache::srcpkgcache=" -o "Dir::Log=$client/log"
  -o "APT::Sandbox::User=$(id -un)" -o "APT::Update::Error-Mode=any"
  -o "Acquire::Languages=none" -o "Acquire::AllowInsecureRepositories=false"
  -o "Acquire::AllowDowngradeToInsecureRepositories=false"
)
apt-get "${opts[@]}" update
(
  cd "$client/downloads"
  apt-get "${opts[@]}" download fusionpanel
)
downloads=("$client"/downloads/*.deb)
test "${#downloads[@]}" -eq 1
cmp "$deb" "${downloads[0]}"
cp "${downloads[0]}" "$base/verified.deb"
dpkg-deb --extract "$base/verified.deb" "$base/extracted"
python3 -B tests/qualification/sprint45/provenance.py create \
  --statement "$base/provenance.json" --package "$base/verified.deb" --root "$base/extracted" \
  --source "$source_sha" --invocation "$invocation" --build-bin "$base/cargo/debug"
gpg --batch --yes --local-user "$fingerprint" --detach-sign \
  --output "$base/provenance.sig" "$base/provenance.json"
gpgv --keyring "$base/trusted.gpg" "$base/provenance.sig" "$base/provenance.json"
python3 -B tests/qualification/sprint45/provenance.py verify \
  --statement "$base/provenance.json" --package "$base/verified.deb" --root "$base/extracted" --source "$source_sha" --invocation "$invocation"

# A modified statement must fail signature verification.
cp "$base/provenance.json" "$base/forged.json"
printf ' ' >> "$base/forged.json"
if gpgv --keyring "$base/trusted.gpg" "$base/provenance.sig" "$base/forged.json" 2>/dev/null; then
  echo 'Modified provenance signature accepted' >&2; exit 1
fi
# A valid statement must reject a modified extracted binary and a wrong source.
mkdir -p "$base/forged-root/usr/bin"
cp "$base/extracted/usr/bin/"{fusionpanel-api,fusionpanel-cli} "$base/forged-root/usr/bin/"
printf x >> "$base/forged-root/usr/bin/fusionpanel-api"
if python3 -B tests/qualification/sprint45/provenance.py verify \
  --statement "$base/provenance.json" --package "$base/verified.deb" --root "$base/forged-root" --source "$source_sha" --invocation "$invocation"; then
  echo 'Modified binary accepted' >&2; exit 1
fi
wrong_source=0000000000000000000000000000000000000000
test "$source_sha" != "$wrong_source"
if python3 -B tests/qualification/sprint45/provenance.py verify \
  --statement "$base/provenance.json" --package "$base/verified.deb" --root "$base/extracted" --source "$wrong_source" --invocation "$invocation"; then
  echo 'Wrong source accepted' >&2; exit 1
fi
# A fresh APT client must reject modified signed metadata.
cp "$base/repo/dists/stable/InRelease" "$base/clean-inrelease"
sed -i 's/^Origin: FusionPanel$/Origin: ForgedPanel/' "$base/repo/dists/stable/InRelease"
! cmp -s "$base/clean-inrelease" "$base/repo/dists/stable/InRelease"
if apt-get "${opts[@]}" -o "Dir::State::lists=$client/tampered-lists" update; then
  echo 'Modified InRelease accepted' >&2; exit 1
fi
mv "$base/clean-inrelease" "$base/repo/dists/stable/InRelease"
repo_packages=("$base"/repo/pool/main/f/fusionpanel/*.deb)
test "${#repo_packages[@]}" -eq 1
printf x >> "${repo_packages[0]}"
rm -- "${downloads[0]}"
if (cd "$client/downloads" && apt-get "${opts[@]}" download fusionpanel); then
  echo 'Modified package accepted' >&2; exit 1
fi
echo 'PASS: signed APT metadata, authenticated package, signed binary provenance, tamper rejection'
