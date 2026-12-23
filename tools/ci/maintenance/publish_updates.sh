#!/usr/bin/env bash
set -euo pipefail
export MERGES="${RUNNER_TEMP:?}/merges"
failed=0
: > "${MERGES}"
gh auth setup-git
list="$(jq -r '.[]' <<< "${BRANCHES:?}")"
while IFS= read -r branch; do
  if ! bash "${0%/*}/publish_update.sh" "${branch}" < /dev/null; then
    echo "::error title=Update not published::${branch} was checked but not published. The message above names the reason."
    failed=1
  fi
done <<< "${list}"
merges="$(jq -cs . "${MERGES}")"
echo "merges=${merges}" >> "${GITHUB_OUTPUT:?}"
exit "${failed}"
