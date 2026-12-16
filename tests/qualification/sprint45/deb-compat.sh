#!/usr/bin/env bash
# Hosted CI only. No package installation, service activation, signing or publishing.
set -euo pipefail
test "${GITHUB_ACTIONS:-}" = true
test "${RUNNER_ENVIRONMENT:-}" = github-hosted
test "$(id -u)" -ne 0
: "${GITHUB_WORKSPACE:?}" "${GITHUB_RUN_ID:?}" "${GITHUB_RUN_ATTEMPT:?}" "${RUNNER_TEMP:?}"
test "$(uname -m)" = x86_64
command -v docker >/dev/null
command -v dpkg-deb >/dev/null
test -r /etc/ssl/certs/ca-certificates.crt
docker_root=$(docker info --format '{{.DockerRootDir}}')
test -n "$docker_root"
df -h "$docker_root"
docker system df
test "$(df -Pk "$docker_root" | awk 'NR==2 {print $4}')" -ge 10485760
df -h / /tmp "$RUNNER_TEMP"
test "$(df -Pk "$RUNNER_TEMP" | awk 'NR==2 {print $4}')" -ge 10485760
base=$(mktemp -d "$RUNNER_TEMP/fp-s45-compat.XXXXXX")
prefix="fp-s45-compat-${GITHUB_RUN_ID}-${GITHUB_RUN_ATTEMPT}"
label="fusionpanel.s45.run=$prefix"
images=(rust:1-bookworm node:22-bookworm debian:12-slim debian:13-slim ubuntu:24.04)
owned_images=()
cleanup() {
  status=$?
  for suffix in rust node deb12 deb13 ubuntu24; do
    name="$prefix-$suffix"
    owner=$(docker container inspect --format '{{index .Config.Labels "fusionpanel.s45.run"}}' "$name" 2>/dev/null || true)
    if [[ "$owner" == "$prefix" ]]; then docker container rm -f "$name" >/dev/null 2>&1 || true; fi
  done
  for image in "${owned_images[@]}"; do docker image rm "$image" >/dev/null 2>&1 || true; done
  rm -rf -- "$base"
  df -h / /tmp "$RUNNER_TEMP"
  exit "$status"
}
trap cleanup EXIT
trap 'exit 130' INT TERM
# Pull sequentially and retain any tags which existed before this job.
for image in "${images[@]}"; do
  if ! docker image inspect "$image" >/dev/null 2>&1; then
    owned_images+=("$image")
    docker pull "$image"
  fi
  docker image inspect --format '{{.Id}} {{json .RepoDigests}}' "$image"
  df -h "$RUNNER_TEMP"
  test "$(df -Pk "$RUNNER_TEMP" | awk 'NR==2 {print $4}')" -ge 5242880
done
mkdir -p "$base/home" "$base/payload/systemd" "$base/payload/packaging" "$base/out"
cp -a "$GITHUB_WORKSPACE/frontend" "$base/frontend"
common=(--rm --user "$(id -u):$(id -g)" --cap-drop ALL --security-opt no-new-privileges
        --read-only --pull never --pids-limit 512 --cpus 2)
docker run "${common[@]}" --tmpfs /tmp:rw,exec,nosuid,nodev,size=256m --name "$prefix-rust" --label "$label" --memory 5g --memory-swap 5g \
  --mount "type=bind,src=$GITHUB_WORKSPACE,dst=/src,readonly" \
  --mount "type=bind,src=$base,dst=/work" --workdir /src \
  -e HOME=/work/home -e CARGO_HOME=/work/cargo -e CARGO_TARGET_DIR=/work/target \
  -e CARGO_BUILD_JOBS=1 -e CARGO_INCREMENTAL=0 -e CARGO_PROFILE_RELEASE_DEBUG=0 \
  rust:1-bookworm bash -c '
    set -euo pipefail
    rustc --version
    cargo build --locked --release -p fusionpanel-api -p fusionpanel-cli
    cargo build --locked --release --manifest-path crates/agent/Cargo.toml --bin fusionpanel-agent --bin fusionpanel-nginx-helper
  '
docker run "${common[@]}" --tmpfs /tmp:rw,exec,nosuid,nodev,size=256m --name "$prefix-node" --label "$label" --memory 2g --memory-swap 2g \
  --mount "type=bind,src=$base,dst=/work" --workdir /work/frontend \
  -e HOME=/work/home -e npm_config_cache=/work/npm-cache -e npm_config_maxsockets=4 \
  node:22-bookworm bash -c 'set -euo pipefail; node --version; npm ci; npm run build'
for binary in fusionpanel-api fusionpanel-cli fusionpanel-agent fusionpanel-nginx-helper; do
  install -m 755 "$base/target/release/$binary" "$base/payload/$binary"
done
cp "$GITHUB_WORKSPACE"/packaging/systemd/{fusionpanel.service,fusionpanel-agent.service,fusionpanel-nginx-helper.service} "$base/payload/systemd/"
install -m 755 "$GITHUB_WORKSPACE/packaging/nginx-include.sh" "$base/payload/packaging/"
mkdir -p "$base/payload/frontend"
cp -a "$base/frontend/dist" "$base/payload/frontend/dist"
sha=$(git -C "$GITHUB_WORKSPACE" rev-parse HEAD)
"$GITHUB_WORKSPACE/packaging/build-deb.sh" --payload-dir "$base/payload" --output-dir "$base/out" --source-sha "$sha"
packages=("$base"/out/*.deb)
test "${#packages[@]}" -eq 1
test -f "${packages[0]}"
deb=${packages[0]}
test "$(dpkg-deb --field "$deb" X-FusionPanel-Source-Commit)" = "$sha"
sha256sum "$deb"
# Run the identical Bookworm-built artifact in each distribution, one at a time.
runtime() {
  local image=$1 suffix=$2 id=$3 version=$4
  docker run "${common[@]}" --name "$prefix-$suffix" --label "$label" --network none \
    --memory 2g --memory-swap 2g --tmpfs /tmp:rw,exec,nosuid,nodev,size=1g \
    --mount "type=bind,src=$deb,dst=/input/package.deb,readonly" \
    --mount "type=bind,src=/etc/ssl/certs/ca-certificates.crt,dst=/fixture-ca.pem,readonly" \
    -e SSL_CERT_FILE=/fixture-ca.pem \
    --mount "type=bind,src=$GITHUB_WORKSPACE/tests/qualification/sprint45/deb-runtime.sh,dst=/test.sh,readonly" \
    "$image" bash /test.sh "$id" "$version"
}
runtime debian:12-slim deb12 debian 12
runtime debian:13-slim deb13 debian 13
runtime ubuntu:24.04 ubuntu24 ubuntu 24.04
