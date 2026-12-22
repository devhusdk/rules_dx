#!/usr/bin/env bash
set -euo pipefail
pr="${PR:?}"
sha="${SHA:?}"
result="${RESULT:-missing}"
if [[ ${result} != success ]]; then
  reason="the checks on ${sha} ended with the result ${result}."
elif answer="$(gh pr merge "${pr}" --squash --match-head-commit "${sha}" 2>&1)"; then
  echo "${answer}"
  exit 0
else
  reason="GitHub refused to merge ${sha}: ${answer}"
fi
echo "::warning title=Update not merged::#${pr}: ${reason//$'\n'/%0A}"
gh pr comment "${pr}" --edit-last --create-if-none --body "Not merged: ${reason}"$'\n\n'"${RUN_URL:?}"
exit 1
