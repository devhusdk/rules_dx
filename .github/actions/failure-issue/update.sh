#!/usr/bin/env bash
set -euo pipefail
export GH_REPO="${GITHUB_REPOSITORY:?}"
export TITLE="${TITLE:?}"
run="${GITHUB_SHA:?} in ${GITHUB_SERVER_URL:?}/${GH_REPO}/actions/runs/${GITHUB_RUN_ID:?}"
number="$(gh issue list --state open --search "in:title \"${TITLE}\"" --json number,title --jq 'map(select(.title == env.TITLE))[0].number // empty')"
case "${PASSED:?}" in
  true)
    if [[ -n ${number} ]]; then
      gh issue close "${number}" --comment "Passed at ${run}"
    fi
    ;;
  false)
    if [[ -n ${number} ]]; then
      gh issue comment "${number}" --body "Failed again at ${run}"
    else
      gh issue create --title "${TITLE}" --body "Failed at ${run}"
    fi
    ;;
  *)
    echo "update.sh: PASSED is true or false, not ${PASSED}" >&2
    exit 2
    ;;
esac
