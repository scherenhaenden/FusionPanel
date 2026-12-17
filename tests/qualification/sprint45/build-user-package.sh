#!/usr/bin/env bash
set -euo pipefail
base=${1:?private scratch directory}
export CARGO_TARGET_DIR="$base/cargo" CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0
export CARGO_PROFILE_DEV_DEBUG=0 npm_config_maxsockets=4 TMPDIR="$base/tmp"
export CARGO_HOME="$base/cargo-home" npm_config_cache="$base/npm-cache"
mkdir -p "$TMPDIR" "$base/payload/systemd" "$base/payload/packaging" "$base/out"
cargo build --locked -p fusionpanel-api -p fusionpanel-cli
cargo build --locked --manifest-path crates/agent/Cargo.toml --bin fusionpanel-agent --bin fusionpanel-nginx-helper
cp -a frontend "$base/frontend"
npm ci --prefix "$base/frontend"
npm run build --prefix "$base/frontend"
for binary in fusionpanel-api fusionpanel-cli fusionpanel-agent fusionpanel-nginx-helper; do
  install -m 755 "$base/cargo/debug/$binary" "$base/payload/$binary"
done
cp packaging/systemd/{fusionpanel.service,fusionpanel-agent.service,fusionpanel-nginx-helper.service} "$base/payload/systemd/"
install -m 755 packaging/nginx-include.sh "$base/payload/packaging/"
mkdir -p "$base/payload/frontend"
cp -a "$base/frontend/dist" "$base/payload/frontend/dist"
packaging/build-deb.sh --payload-dir "$base/payload" --output-dir "$base/out" --source-sha "$(git rev-parse HEAD)"
