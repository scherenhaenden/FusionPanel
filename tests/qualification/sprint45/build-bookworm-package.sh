#!/usr/bin/env bash
set -euo pipefail
base=${1:?private scratch directory}
export CARGO_TARGET_DIR="$base/cargo" CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0
export CARGO_PROFILE_DEV_DEBUG=0 npm_config_maxsockets=4 TMPDIR="$base/tmp"
export CARGO_HOME="$base/cargo-home" npm_config_cache="$base/npm-cache"
mkdir -p "$TMPDIR" "$base/payload/systemd" "$base/payload/packaging" "$base/out"
# Build against Bookworm's glibc so the identical package can run in Debian 12.
command -v docker >/dev/null
image=rust:1-bookworm
owned=false
if ! docker image inspect "$image" >/dev/null 2>&1; then
  owned=true
  docker pull "$image"
fi
cleanup_image() {
  if [[ "$owned" == true ]]; then docker image rm "$image" >/dev/null 2>&1 || true; fi
}
trap cleanup_image EXIT
mkdir -p "$base/cargo-home" "$base/cargo" "$base/tmp"
docker run --rm --user "$(id -u):$(id -g)" --cap-drop ALL --security-opt no-new-privileges \
  --pids-limit 512 --cpus 2 --memory 5g --memory-swap 5g \
  --mount "type=bind,src=$PWD,dst=/src,readonly" \
  --mount "type=bind,src=$base,dst=/work" --workdir /src \
  -e HOME=/work -e CARGO_HOME=/work/cargo-home -e CARGO_TARGET_DIR=/work/cargo \
  -e CARGO_BUILD_JOBS=2 -e CARGO_INCREMENTAL=0 -e CARGO_PROFILE_DEV_DEBUG=0 -e TMPDIR=/work/tmp \
  "$image" bash -c 'set -euo pipefail
    cargo build --locked -p fusionpanel-api -p fusionpanel-cli
    cargo build --locked --manifest-path crates/agent/Cargo.toml --bin fusionpanel-agent --bin fusionpanel-nginx-helper
  '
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
