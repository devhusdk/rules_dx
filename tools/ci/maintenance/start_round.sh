#!/usr/bin/env bash
set -euo pipefail
pr="${PR:?}"
base="${BASE:?}"
repo="${GH_REPO:?}"
errors="${RUNNER_TEMP:?}/merge-errors"
pull="$(gh pr view "${pr}" --json state,headRefName,headRefOid --jq '"\(.state) \(.headRefName) \(.headRefOid)"')"
read -r state branch head <<< "${pull}"
if [[ ${state} != OPEN ]]; then
  echo "#${pr} is ${state}, so there is nothing to merge."
  exit 0
fi
main="$(gh api "repos/${repo}/commits/${base}" --jq .sha)"
if ! merged="$(gh api "repos/${repo}/merges" -f "base=${branch}" -f "head=${main}" -f "commit_message=Merge ${base} into ${branch}" --jq .sha 2> "${errors}")"; then
  exec bash "${0%/*}/not_merged.sh" "${pr}" "GitHub could not merge ${base} at ${main} into ${branch}: $(< "${errors}")"
fi
sha="${merged:-${head}}"
echo "Testing ${sha}, which holds ${base} at ${main}."
printf '%s\n' "sha=${sha}" "main=${main}" >> "${GITHUB_OUTPUT:?}"
