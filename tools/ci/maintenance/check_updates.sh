#!/usr/bin/env bash
set -euo pipefail
updates="${UPDATES:?}"
records="${RUNNER_TEMP:?}/update-records"
accepted=()
failed=0
mkdir -p "${updates}"
find "${updates}" -type f -name update.json -print0 | sort -z > "${records}"
while IFS= read -r -d '' record; do
  folder="${record%/update.json}"
  branch="${folder#"${updates}/"}"
  code=0
  bash "${0%/*}/check_update.sh" "${branch}" || code=$?
  case "${code}" in
    0) accepted+=("${branch}") ;;
    3) ;;
    *) failed=1 ;;
  esac
done < "${records}"
branches="$(jq -cn '$ARGS.positional' --args "${accepted[@]}")"
echo "branches=${branches}" >> "${GITHUB_OUTPUT:?}"
exit "${failed}"
