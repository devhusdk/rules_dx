#!/usr/bin/env bash
set -euo pipefail
workflow=${GITHUB_WORKFLOW_REF%@*}
runs=$(gh api "repos/$GITHUB_REPOSITORY/actions/workflows/${workflow##*/}/runs?branch=$GITHUB_REF_NAME&status=completed&per_page=100" \
  --jq '.workflow_runs[] | "\(.id) \(.conclusion) \(.head_sha)"')
while read -r id conclusion sha; do
  if [[ -n $id ]] && ((id < GITHUB_RUN_ID)) && [[ $conclusion != cancelled ]]; then
    printf 'sha=%s\n' "$sha"
    exit 0
  fi
done <<< "$runs"
