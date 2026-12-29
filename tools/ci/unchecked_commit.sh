#!/usr/bin/env bash
set -euo pipefail
run=true
if [[ ${GITHUB_EVENT_NAME:?} == schedule ]]; then
  checks=$(gh api --method GET "repos/${GITHUB_REPOSITORY:?}/commits/${GITHUB_SHA:?}/check-runs" -f check_name="${DX_FULL_CHECK:?}" -f filter=all \
    --jq '[.check_runs[] | select(.conclusion == "success" or .conclusion == "failure")] | length')
  ((checks == 0)) || run=false
fi
echo "run=$run" >>"${GITHUB_OUTPUT:?}"
