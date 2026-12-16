#!/usr/bin/env bash
set -euo pipefail
test "${GITHUB_ACTIONS:-}" = true
test "${RUNNER_ENVIRONMENT:-}" = github-hosted
base="/tmp/p43-${GITHUB_RUN_ID:?}-${GITHUB_RUN_ATTEMPT:?}"
test ! -L "$base"
test -d "$base" || exit 0
test "$(stat -c %u "$base")" = "$(id -u)"
pbase="$base/podman"
result=0
if [[ -f "$pbase/containers.conf" ]]; then
  export HOME="$pbase/home" XDG_CONFIG_HOME="$pbase/config" XDG_DATA_HOME="$pbase/data"
  export XDG_CACHE_HOME="$pbase/cache" XDG_RUNTIME_DIR="$pbase/runtime" TMPDIR="$pbase/tmp"
  export CONTAINERS_CONF="$pbase/containers.conf"
  p() { timeout 90 podman --remote=false --root "$pbase/storage" --runroot "$pbase/runroot" --storage-driver=vfs --tmpdir "$pbase/tmp" "$@"; }
  if p info --format json > "$base/info.json"; then
    python3 - "$base/info.json" "$pbase/storage" <<'PY'
import json, pathlib, sys
info = json.loads(pathlib.Path(sys.argv[1]).read_text())
assert info["host"]["security"]["rootless"] is True
assert pathlib.Path(info["store"]["graphRoot"]).resolve() == pathlib.Path(sys.argv[2]).resolve()
PY
    # This store was created exclusively for this run.
    p rm --all --force >/dev/null || result=1
    p rmi --all --force >/dev/null || result=1
  else
    echo 'Podman cleanup could not verify isolated store' >&2
    result=1
  fi
fi
python3 - "$base" <<'PY' || result=1
import os, pathlib, signal, sys, time
base = pathlib.Path(sys.argv[1]).resolve()
for f in base.rglob("pause.pid"):
    try:
        pid = int(f.read_text().strip())
        proc = pathlib.Path("/proc") / str(pid)
        if not proc.exists():
            continue
        if proc.stat().st_uid != os.getuid():
            raise RuntimeError("pause owner mismatch")
        cmd = (proc / "cmdline").read_bytes().split(b"\0")[0].decode()
        if pathlib.Path(cmd).name not in ("catatonit", "podman"):
            raise RuntimeError("unexpected pause process")
        boot = next(int(s.split()[1]) for s in pathlib.Path("/proc/stat").read_text().splitlines() if s.startswith("btime "))
        ticks = int((proc / "stat").read_text().rsplit(")", 1)[1].split()[19])
        marker = base / ".created"
        if not marker.is_file():
            raise RuntimeError("run marker missing")
        if boot + ticks / os.sysconf("SC_CLK_TCK") < marker.stat().st_mtime - 5:
            raise RuntimeError("pause process predates run")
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
PY
if [[ "$result" = 0 ]]; then
  rm -rf -- "$base"
else
  echo 'Cleanup unconfirmed; preserving isolated scratch for inspection' >&2
fi
exit "$result"
