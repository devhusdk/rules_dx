#!/usr/bin/env bash
set -euo pipefail
pr="${PR:?}"
sha="${SHA:?}"
main="${MAIN:?}"
base="${BASE:?}"
commits="repos/${GH_REPO:?}/commits/${base}"
result="${RESULT:-missing}"
changed="${RUNNER_TEMP:?}/changed-paths"

refuse() {
  exec bash "${0%/*}/not_merged.sh" "${pr}" "$1"
}

if [[ ${result} != success ]]; then
  refuse "the checks on ${sha} ended with the result ${result}."
fi
branch="$(gh pr view "${pr}" --json headRefName --jq .headRefName)"
now="$(gh api "${commits}" --jq .sha)"
git fetch --quiet --no-tags --depth=1 origin "${main}" "${sha}" "${now}"
if ! reason="$(bash "${0%/*}/update_paths.sh" "${branch}" "${main}" "${sha}")"; then
  refuse "${sha} is not an update that CI may merge: ${reason:-its changes could not be read.}"
fi
git diff-tree -r -z --name-only --no-renames "${main}" "${sha}" > "${changed}"
mapfile -d '' -t paths < "${changed}"
reason="${base} changed a file of this update"
if git --literal-pathspecs diff-tree -r --quiet "${main}" "${now}" -- "${paths[@]}"; then
  if answer="$(gh pr merge "${pr}" --squash --match-head-commit "${sha}" 2>&1)"; then
    echo "Merged #${pr}: ${sha} passed with ${base} at ${main}, and ${base} at ${now} changes no file of it. ${answer}"
    exit 0
  fi
  latest="$(gh api "${commits}" --jq .sha)"
  if [[ ${latest} == "${now}" ]]; then
    refuse "GitHub refused to merge ${sha}: ${answer}"
  fi
  reason="${base} moved while GitHub merged this update"
fi
if [[ ${LAST:?} == true ]]; then
  refuse "${reason}, and no round of checks is left. The last round checked ${sha} with ${base} at ${main}."
fi
echo "${reason}, so the next round checks #${pr} again. This round checked ${sha} with ${base} at ${main}."
echo "main_moved=true" >> "${GITHUB_OUTPUT:?}"
