#!/usr/bin/env bash
set -euo pipefail
run=true
if [[ ${GITHUB_EVENT_NAME:?} == schedule ]]; then
  repo="repos/${GITHUB_REPOSITORY:?}"
  newest=$(gh api "$repo/commits/${GITHUB_REF_NAME:?}" --jq .sha)
  checks=$(gh api --method GET "$repo/commits/${newest:?}/check-runs" -f check_name="${DX_FULL_CHECK:?}" -f filter=all \
    --jq '[.check_runs[] | select(.conclusion == "success" or .conclusion == "failure")] | length')
  if ((checks > 0)); then
    run=false
  elif [[ $newest != "${GITHUB_SHA:?}" ]]; then
    gh api --method POST "$repo/actions/workflows/ci.yml/dispatches" -f ref="$GITHUB_REF_NAME"
    run=false
  fi
fi
echo "run=$run" >>"${GITHUB_OUTPUT:?}"
