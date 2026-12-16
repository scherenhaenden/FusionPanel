#!/usr/bin/env bash
# Never run these scripts on a developer machine or a self-hosted runner.
set -euo pipefail
[[ "${GITHUB_ACTIONS:-}" == true && "${RUNNER_ENVIRONMENT:-}" == github-hosted && "${FUSIONPANEL_S42_CI:-}" == 1 ]] || {
  echo "This fixture requires a disposable GitHub-hosted runner." >&2
  exit 1
}
