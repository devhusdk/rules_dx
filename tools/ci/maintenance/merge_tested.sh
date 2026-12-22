#!/usr/bin/env bash
set -euo pipefail
pr="${PR:?}"
sha="${SHA:?}"
main="${MAIN:?}"
base="${BASE:?}"
commits="repos/${GH_REPO:?}/commits/${base}"
result="${RESULT:-missing}"

refuse() {
  exec bash "${0%/*}/not_merged.sh" "${pr}" "$1"
}

if [[ ${result} != success ]]; then
  refuse "the checks on ${sha} ended with the result ${result}."
fi
now="$(gh api "${commits}" --jq .sha)"
if [[ ${now} == "${main}" ]]; then
  if answer="$(gh pr merge "${pr}" --squash --match-head-commit "${sha}" 2>&1)"; then
    echo "Merged #${pr}: ${sha} passed with ${base} at ${main}. ${answer}"
    exit 0
  fi
  now="$(gh api "${commits}" --jq .sha)"
  if [[ ${now} == "${main}" ]]; then
    refuse "GitHub refused to merge ${sha}: ${answer}"
  fi
fi
if [[ ${LAST:?} == true ]]; then
  refuse "${base} moved during each round of checks. The last round checked ${sha} with ${base} at ${main}."
fi
echo "${base} moved from ${main} to ${now} while ${sha} was checked, so the next round checks #${pr} again."
echo "main_moved=true" >> "${GITHUB_OUTPUT:?}"
