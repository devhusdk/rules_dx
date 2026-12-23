#!/usr/bin/env bash
set -euo pipefail
title="nightly CI failed"
number="$(gh issue list --state open --search "in:title \"${title}\"" --json number,title --jq "map(select(.title == \"${title}\"))[0].number // empty")"
if [[ ${PASSED:?} == true ]]; then
  if [[ -n ${number} ]]; then
    gh issue close "${number}" --comment "Nightly CI passed in ${RUN_URL:?}"
  fi
elif [[ -n ${number} ]]; then
  gh issue comment "${number}" --body "Nightly CI failed again in ${RUN_URL:?}"
else
  gh issue create --title "${title}" --body "Nightly CI failed in ${RUN_URL:?}"
fi
