#!/usr/bin/env bash
set -euo pipefail
[[ ${GITHUB_ACTIONS:-} == true && ${RUNNER_ENVIRONMENT:-} == github-hosted && $(id -u) != 0 ]] || {
  echo 'Requires an unprivileged GitHub-hosted runner' >&2
  exit 1
}
[[ $(uname -m) == x86_64 ]]
umask 077
tools=$(mktemp -d "${RUNNER_TEMP:?}/fp-s48-cert.XXXXXXXX")
trap 'rm -rf -- "$tools"' EXIT
base=https://github.com/google/go-containerregistry/releases/download/v0.20.3
archive=go-containerregistry_Linux_x86_64.tar.gz
curl -fsSL --retry 3 --max-time 120 --max-filesize 25000000 "$base/$archive" -o "$tools/$archive"
curl -fsSL --retry 3 --max-time 60 --max-filesize 100000 "$base/checksums.txt" -o "$tools/checksums.txt"
(cd "$tools"; grep "  $archive\$" checksums.txt | sha256sum --check --status)
tar -xzf "$tools/$archive" -C "$tools" crane
chmod 700 "$tools/crane"
image=quay.io/jetstack/cert-manager-controller:v1.17.0
digest=$(timeout 120s "$tools/crane" digest --platform=linux/amd64 "$image")
[[ $digest =~ ^sha256:[a-f0-9]{64}$ ]]
echo "cert-manager controller: $image@$digest"
# Export the official image as an archive without a container runtime.
# Bound the archive size and extract only the controller executable.
(ulimit -f 131072; timeout 180s "$tools/crane" export --platform=linux/amd64 \
  "quay.io/jetstack/cert-manager-controller@$digest" "$tools/image.tar")
tar -xOf "$tools/image.tar" app/cmd/controller/controller > "$tools/controller"
chmod 700 "$tools/controller"
"$tools/controller" --help >/dev/null
curl -fsSL --retry 3 --max-time 120 --max-filesize 3000000 \
  https://github.com/cert-manager/cert-manager/releases/download/v1.17.0/cert-manager.crds.yaml \
  -o "$tools/crds.yaml"
echo 'Downloaded cert-manager v1.17.0 CRDs:'
sha256sum "$tools/crds.yaml"
FP_S48_TLS=1 FP_S48_CERT_MANAGER="$tools/controller" FP_S48_CERT_CRDS="$tools/crds.yaml" \
  bash tests/e2e/sprint48-user/run.sh
