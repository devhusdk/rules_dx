#!/usr/bin/env bash
set -euo pipefail
pr="${PR:?}"
base="${BASE:?}"
expected="${EXPECTED:?}"
repo="${GH_REPO:?}"
errors="${RUNNER_TEMP:?}/merge-errors"

refuse() {
  exec bash "${0%/*}/not_merged.sh" "${pr}" "$1"
}

pull="$(gh pr view "${pr}" --json state,headRefName,headRefOid --jq '"\(.state) \(.headRefName) \(.headRefOid)"')"
read -r state branch head <<< "${pull}"
if [[ ${state} != OPEN ]]; then
  echo "#${pr} is ${state}, so there is nothing to merge."
  exit 0
fi
if [[ ${head} != "${expected}" ]]; then
  refuse "${branch} is at ${head}, not at ${expected}, the commit that CI pushed. CI tests and merges only its own commits."
fi
main="$(gh api "repos/${repo}/commits/${base}" --jq .sha)"
if ! merged="$(gh api "repos/${repo}/merges" -f "base=${branch}" -f "head=${main}" -f "commit_message=Merge ${base} into ${branch}" --jq '[.sha, .parents[].sha] | join(" ")' 2> "${errors}")"; then
  refuse "GitHub could not merge ${base} at ${main} into ${branch}: $(< "${errors}")"
fi
sha="${expected}"
if [[ -n ${merged} ]]; then
  read -r sha parents <<< "${merged}"
  if [[ ${parents} != "${expected} ${main}" ]]; then
    refuse "${branch} moved from ${expected} before ${base} was merged into it. The merge ${sha} has the parents ${parents}."
  fi
fi
echo "Testing ${sha}, which holds ${base} at ${main}."
printf '%s\n' "sha=${sha}" "main=${main}" >> "${GITHUB_OUTPUT:?}"
