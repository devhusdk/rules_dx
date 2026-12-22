#!/usr/bin/env bash
set -euo pipefail
ledger="${RUNNER_TEMP:?}/ledger.json"
mapfile -t paths < "${RUNNER_TEMP}/paths.txt"
status=0
RELEASE_DRY_RUN=0 RELEASE_APPROVE=1 bazel run //deploy/private/release:release_driver -- "${RELEASE_TAG:?}" "${CANDIDATE_COMMIT:?}" "${paths[@]}" > "${ledger}" || status=$?
{
  echo '```json'
  cat "${ledger}"
  echo '```'
} >> "${GITHUB_STEP_SUMMARY:?}"
exit "${status}"
