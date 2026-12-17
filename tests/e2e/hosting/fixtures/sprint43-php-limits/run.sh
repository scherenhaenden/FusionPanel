#!/usr/bin/env bash
set -euo pipefail
[[ ${GITHUB_ACTIONS:-} == true && ${RUNNER_ENVIRONMENT:-} == github-hosted && $(id -u) != 0 ]] || {
  echo 'Requires an unprivileged GitHub-hosted runner' >&2
  exit 1
}
: "${GITHUB_RUN_ID:?}" "${GITHUB_RUN_ATTEMPT:?}"
scratch="/tmp/fp-s43-php-limits-${GITHUB_RUN_ID}-${GITHUB_RUN_ATTEMPT}"
test ! -e "$scratch"
df -h / /tmp
test "$(df -Pk /tmp | awk 'NR==2 {print $4}')" -ge 10485760
mkdir -p "$scratch"/{archives/partial,lists/partial,root,rendered}
cleanup() {
  result=$?
  trap - EXIT
  if [[ "$scratch" == "/tmp/fp-s43-php-limits-${GITHUB_RUN_ID}-${GITHUB_RUN_ATTEMPT}" && ! -L "$scratch" ]]; then
    rm -rf -- "$scratch" || result=1
  fi
  df -h /tmp
  exit "$result"
}
trap cleanup EXIT
apt_options=(-o "Dir::State::lists=$scratch/lists" -o "Dir::Cache::archives=$scratch/archives" -o Debug::NoLocking=1 -o "APT::Sandbox::User=$(id -un)" -o Dir::Cache::pkgcache= -o Dir::Cache::srcpkgcache=)
apt-get "${apt_options[@]}" update
apt-get --download-only "${apt_options[@]}" -y --no-install-recommends install --reinstall php8.3-fpm nginx
for deb in "$scratch"/archives/*.deb; do dpkg-deb -x "$deb" "$scratch/root"; done
export CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
export CARGO_TARGET_DIR="$scratch/cargo" FP_UID_RENDER_DIR="$scratch/rendered"
timeout 32m cargo test --locked --manifest-path crates/agent/Cargo.toml --lib \
  php_wp_host::live_tests::export_nonroot_container_pools -- --ignored --exact --test-threads=1
timeout 8m cargo build --locked --manifest-path tests/e2e/hosting/fixtures/sprint43-php-limits/harness/Cargo.toml
export LD_LIBRARY_PATH="$scratch/root/usr/lib/x86_64-linux-gnu:$scratch/root/lib/x86_64-linux-gnu"
export FP_PHP_FPM="$scratch/root/usr/sbin/php-fpm8.3" FP_NGINX_BIN="$scratch/root/usr/sbin/nginx"
export FP_RATE_HARNESS="$CARGO_TARGET_DIR/debug/s43-php-limits-harness"
"$FP_PHP_FPM" -n -v
"$FP_NGINX_BIN" -v
timeout 3m python3 tests/e2e/hosting/fixtures/sprint43-php-limits/probe.py "$scratch"
