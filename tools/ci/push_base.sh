#!/usr/bin/env bash
set -euo pipefail
: "${GITHUB_WORKFLOW_REF:?}" "${GITHUB_REPOSITORY:?}" "${GITHUB_REF_NAME:?}" "${GITHUB_RUN_ID:?}" "${GITHUB_SHA:?}"
max_commits_behind=${DX_PUSH_BASE_MAX_COMMITS:-50}
workflow=${GITHUB_WORKFLOW_REF%@*}
api=repos/${GITHUB_REPOSITORY}
runs=$(gh api "${api}/actions/workflows/${workflow##*/}/runs?branch=${GITHUB_REF_NAME}&status=completed&per_page=100" \
  --jq '.workflow_runs[] | "\(.id) \(.conclusion) \(.head_sha)"')
while read -r id conclusion sha; do
  if [[ -z ${id} ]] || ((id >= GITHUB_RUN_ID)) || [[ ${conclusion} == cancelled ]]; then
    continue
  fi
  if [[ ${conclusion} != success ]]; then
    unfinished=$(gh api "${api}/actions/runs/${id}/jobs?per_page=100" \
      --jq '[.jobs[] | select(.name | startswith("check")) | select(.conclusion != "success" and .conclusion != "failure")] | length')
    if ((unfinished > 0)); then
      continue
    fi
  fi
  behind=$(gh api "${api}/compare/${sha}...${GITHUB_SHA}" --jq .ahead_by)
  if ((behind <= max_commits_behind)); then
    printf 'sha=%s\n' "${sha}"
  fi
  exit 0
done <<< "${runs}"
