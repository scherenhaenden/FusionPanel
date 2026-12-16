#!/usr/bin/env bash
# Hosted-only rootless Podman capability probe. No external images or host services.
set -euo pipefail
umask 077
test "${GITHUB_ACTIONS:-}" = true
test "${RUNNER_ENVIRONMENT:-}" = github-hosted
test "$(id -u)" -ne 0
base=${FP_S43_PODMAN_DIR:?private scratch directory}
for tool in podman cc timeout python3; do
  command -v "$tool" >/dev/null || { echo "BLOCKED: missing $tool" >&2; exit 2; }
done
mkdir -p "$base"/{home,config,data,cache,runtime,storage,runroot,tmp,context}
chmod 700 "$base/runtime"
export HOME="$base/home" XDG_CONFIG_HOME="$base/config" XDG_DATA_HOME="$base/data"
export XDG_CACHE_HOME="$base/cache" XDG_RUNTIME_DIR="$base/runtime" TMPDIR="$base/tmp"
export CONTAINERS_CONF="$base/containers.conf"
printf '[engine]\nevents_logger = "file"\n' > "$CONTAINERS_CONF"
name="fp-s43-probe-${GITHUB_RUN_ID:?}-${GITHUB_RUN_ATTEMPT:?}"
image="localhost/$name:probe"
p() {
  timeout 120 podman --remote=false --root "$base/storage" --runroot "$base/runroot" \
    --storage-driver=vfs --tmpdir "$base/tmp" "$@"
}
cleanup() {
  local result=$?
  if [[ "${engine_ok:-false}" == true ]]; then
    p rm -f --ignore "$name" >/dev/null 2>&1 || { echo 'Container cleanup unconfirmed' >&2; result=1; }
    p rmi --ignore "$image" >/dev/null 2>&1 || { echo 'Image cleanup unconfirmed' >&2; result=1; }
  fi
  # Rootless Podman can leave a pause process. Only stop a process identified
  # by a pidfile inside this run's private runtime and verified as ours.
  python3 - "$base" <<'PY_CLEAN' || result=1
import os, pathlib, signal, sys, time
base = pathlib.Path(sys.argv[1]).resolve()
for pidfile in base.rglob("pause.pid"):
    try:
        pid = int(pidfile.read_text().strip())
        proc = pathlib.Path("/proc") / str(pid)
        if not proc.exists():
            continue
        if proc.stat().st_uid != os.getuid():
            raise RuntimeError("pause process owner mismatch")
        cmd = (proc / "cmdline").read_bytes().split(b"\0")[0].decode()
        if pathlib.Path(cmd).name not in ("catatonit", "podman"):
            raise RuntimeError("unexpected pause process")
        boot = next(int(s.split()[1]) for s in pathlib.Path("/proc/stat").read_text().splitlines()
                    if s.startswith("btime "))
        ticks = int((proc / "stat").read_text().rsplit(")", 1)[1].split()[19])
        started = boot + ticks / os.sysconf("SC_CLK_TCK")
        if started < base.stat().st_mtime - 5:
            raise RuntimeError("pause process predates this run")
        os.kill(pid, signal.SIGTERM)
        for _ in range(30):
            if not proc.exists():
                break
            time.sleep(0.1)
        if proc.exists():
            raise RuntimeError("pause process still running")
    except FileNotFoundError:
        pass
    except (OSError, ValueError, RuntimeError) as error:
        print("Pause cleanup unconfirmed:", error, file=sys.stderr)
        raise SystemExit(1)
PY_CLEAN
  exit "$result"
}
trap cleanup EXIT
podman --version
if ! p info --format json > "$base/info.json" 2> "$base/info.err"; then
  echo 'BLOCKED: rootless Podman info failed with isolated storage' >&2
  tail -c 3000 "$base/info.err" >&2
  exit 2
fi
python3 - "$base/info.json" "$base/storage" <<'PY'
import json, pathlib, sys
info = json.loads(pathlib.Path(sys.argv[1]).read_text())
rootless = info.get("host", {}).get("security", {}).get("rootless")
graph = info.get("store", {}).get("graphRoot")
print("Podman rootless:", rootless, "isolated graph root:", graph)
if rootless is not True or pathlib.Path(graph or "/").resolve() != pathlib.Path(sys.argv[2]).resolve():
    raise SystemExit("BLOCKED: Podman is not rootless or storage is outside scratch")
PY
engine_ok=true
cat > "$base/context/service.c" <<'C'
#include <unistd.h>
int main(void) {
    for (;;) pause();
    return 0;
}
C
cc -static -Os -s -o "$base/context/service" "$base/context/service.c" || {
  echo 'BLOCKED: static C toolchain unavailable' >&2; exit 2;
}
chmod 755 "$base/context/service"
cat > "$base/context/Containerfile" <<'EOF'
FROM scratch
COPY service /service
ENTRYPOINT ["/service"]
EOF
p build --network none --pull=never --tag "$image" "$base/context"
p run --detach --name "$name" --network none --read-only --cap-drop all \
  --security-opt no-new-privileges --user 65534:65534 --pids-limit 32 \
  --memory 64m --cpus 1 "$image" >/dev/null
require_running() {
  local running
  running=$(p inspect --format '{{.State.Running}}' "$name")
  if [[ "$running" != true ]]; then
    p logs "$name" >&2 || true
    p inspect --format '{{.State.Status}} exit={{.State.ExitCode}} error={{.State.Error}}' "$name" >&2 || true
    echo 'Container did not remain running' >&2
    return 1
  fi
}
require_running
p stop --time 2 "$name" >/dev/null
test "$(p inspect --format '{{.State.Running}}' "$name")" = false
p start "$name" >/dev/null
require_running
p stop --time 2 "$name" >/dev/null
echo 'PASS: rootless Podman scratch image build, container start/stop/restart with limits'
