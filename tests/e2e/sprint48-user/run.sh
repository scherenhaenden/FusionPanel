#!/usr/bin/env bash
set -euo pipefail
[[ ${GITHUB_ACTIONS:-} == true && ${RUNNER_ENVIRONMENT:-} == github-hosted && $(id -u) != 0 ]] || {
  echo 'Requires an unprivileged GitHub-hosted runner' >&2
  exit 1
}
[[ $(uname -m) == x86_64 ]]
umask 077
tools=$(mktemp -d "${RUNNER_TEMP:?}/fp-s48-tools.XXXXXXXX")
trap 'rm -rf -- "$tools"' EXIT
base=https://dl.k8s.io/release/v1.32.0/bin/linux/amd64
for binary in kube-apiserver kubectl; do
  curl -fsSL --retry 3 --max-time 180 "$base/$binary" -o "$tools/$binary"
  curl -fsSL --retry 3 --max-time 60 "$base/$binary.sha256" -o "$tools/$binary.sha256"
  printf '%s  %s\n' "$(cat "$tools/$binary.sha256")" "$tools/$binary" | sha256sum --check --status
  chmod 700 "$tools/$binary"
done
release=https://github.com/etcd-io/etcd/releases/download/v3.5.16
archive=etcd-v3.5.16-linux-amd64.tar.gz
curl -fsSL --retry 3 --max-time 120 "$release/$archive" -o "$tools/$archive"
curl -fsSL --retry 3 --max-time 60 "$release/SHA256SUMS" -o "$tools/SHA256SUMS"
(cd "$tools"; grep "  $archive\$" SHA256SUMS | sha256sum --check --status)
tar -xzf "$tools/$archive" -C "$tools" --strip-components=1 etcd-v3.5.16-linux-amd64/etcd
chmod 700 "$tools/etcd"
FP_S48_TOOLS="$tools" node tests/e2e/sprint48-user/run.mjs
