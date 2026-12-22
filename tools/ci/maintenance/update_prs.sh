#!/usr/bin/env bash
set -euo pipefail
base="${BASE:?}"
results="${RUNNER_TEMP:?}/update-prs.jsonl"
gh auth setup-git
code=0
dx update --pr --allow-major --automerge=all --output=json | tee "${results}" || code=$?
untested="$(jq -r 'select(.code == "update_pr_untested") | .scope[]' "${results}")"
if [[ -n ${untested} ]]; then
  mapfile -t branches <<< "${untested}"
  bazel run --noshow_progress //cli/exec_update:plan_merges -- "${base}" "${branches[@]}"
fi
exit "${code}"
