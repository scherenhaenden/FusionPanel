#!/usr/bin/env bash
# Diagnostic only. This never qualifies Kubernetes worker execution.
set -euo pipefail
[[ ${GITHUB_ACTIONS:-} == true && ${RUNNER_ENVIRONMENT:-} == github-hosted && $(id -u) != 0 ]] || {
  echo 'Requires an unprivileged GitHub-hosted runner' >&2
  exit 1
}
blocked=()
echo "Kernel: $(uname -r)"
if [[ ! -r /sys/fs/cgroup/cgroup.controllers ]]; then
  blocked+=("cgroup v2 unavailable")
else
  echo "cgroup v2 controllers: $(cat /sys/fs/cgroup/cgroup.controllers)"
fi
if ! command -v unshare >/dev/null || ! timeout 10s unshare --user --map-root-user --net true; then
  blocked+=("unprivileged user and network namespaces unavailable")
fi
if ! command -v systemd-run >/dev/null || ! timeout 10s systemctl --user show-environment >/dev/null 2>&1; then
  blocked+=("systemd user manager unavailable")
else
  # The scope and empty child cgroup are removed immediately after this probe.
  if ! timeout 20s systemd-run --user --scope --quiet -p "Delegate=cpu cpuset memory pids" bash -c '
    set -eu
    path=$(cut -d: -f3 /proc/self/cgroup)
    test -n "$path"
    dir="/sys/fs/cgroup$path"
    test -w "$dir/cgroup.subtree_control"
    controllers=$(cat "$dir/cgroup.controllers")
    echo "Delegated controllers: $controllers"
    for controller in cpu cpuset memory pids; do
      case " $controllers " in
        *" $controller "*) ;;
        *) echo "Missing delegated controller: $controller" >&2; exit 1 ;;
      esac
    done
    child="$dir/fp-s48-preflight-$$"
    mkdir "$child"
    rmdir "$child"
  '; then
    blocked+=("delegated user cgroup scope unavailable")
  fi
fi
if [[ -r /proc/sys/kernel/apparmor_restrict_unprivileged_userns ]]; then
  echo "AppArmor userns restriction: $(cat /proc/sys/kernel/apparmor_restrict_unprivileged_userns)"
fi
if (( ${#blocked[@]} )); then
  printf 'BLOCKED: %s\n' "${blocked[@]}"
  echo 'Diagnostic completed. No Kubernetes worker was started or qualified.'
  if [[ ${1:-} == --require-worker ]]; then exit 1; fi
else
  echo 'PREFLIGHT ONLY: namespace and cgroup probes succeeded.'
  echo 'K3s binary-specific AppArmor policy, runtime, pods, logs and metrics remain unverified.'
fi
