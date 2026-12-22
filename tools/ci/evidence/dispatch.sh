#!/usr/bin/env bash
set -euo pipefail
issue="${DX_NUMBER:?}"
ref="${DX_DEFAULT_BRANCH:?}"
reply() {
  gh issue comment "${issue}" --body "$1"
}
runs() {
  gh run list --workflow evidence.yml --branch "${ref}" --event workflow_dispatch --limit 50 --json databaseId,url "$@"
}

if [[ ${DX_IS_PR:?} == true ]]; then
  ref="$(gh pr view "${issue}" --json headRefName,isCrossRepository --jq 'if .isCrossRepository then "" else .headRefName end')"
  if [[ -z ${ref} ]]; then
    reply "/evidence needs a pull request branch in this repository."
    exit 1
  fi
fi
IFS= read -r line <<< "${DX_BODY:?}"
line="${line%$'\r'}"
read -ra tokens <<< "${line#/evidence}"
args=()
key=
for token in ${tokens[@]+"${tokens[@]}"}; do
  case "${token}" in
    platforms=* | task=* | scope=* | test_timeout=* | displays=* | android=* | qualify=* | relocate=* | release_cell=* | flags=* | accept_licenses=* | windows_symlinks=*)
      key="${token%%=*}"
      args+=("${token}")
      ;;
    *)
      if [[ ${key} != scope && ${key} != flags ]]; then
        reply "/evidence could not read '${token}'. Use platforms=, task=, scope=, test_timeout=, displays=, android=, qualify=, relocate=, release_cell=, flags=, accept_licenses= or windows_symlinks=."
        exit 1
      fi
      args[${#args[@]} - 1]+=" ${token}"
      ;;
  esac
done
concurrency_key="$(printf '%s\n' ${args[@]+"${args[@]}"} | sha256sum | cut -c1-64)"
fields=()
for arg in ${args[@]+"${args[@]}"} "concurrency_key=${concurrency_key}"; do
  fields+=(-f "${arg}")
done
before="$(runs --jq '[.[].databaseId] | tostring')"
if ! gh workflow run evidence.yml --ref "${ref}" "${fields[@]}"; then
  reply "/evidence could not dispatch evidence.yml on ${ref}."
  exit 1
fi
url=
for ((poll = 0; poll < 30; poll++)); do
  url="$(runs --jq "[.[] | select([.databaseId] | inside(${before}) | not)] | first | .url // empty")"
  if [[ -n ${url} ]]; then
    break
  fi
  sleep 2
done
reply "Evidence started on \`${ref}\`: ${url:-${GITHUB_SERVER_URL:?}/${GITHUB_REPOSITORY:?}/actions/workflows/evidence.yml}"
