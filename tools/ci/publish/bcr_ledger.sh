#!/usr/bin/env bash
set -euo pipefail
tag="${TAG:?}"
status=0
bazel run //deploy/private/release:bcr_ledger -- "rules_dx@${tag#v}" "${RESULT:?}" "${PR_URL-}" > ledger.json || status=$?
{
  echo '```json'
  cat ledger.json
  echo '```'
} >> "${GITHUB_STEP_SUMMARY:?}"
exit "${status}"
