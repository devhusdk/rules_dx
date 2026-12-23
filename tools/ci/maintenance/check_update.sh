#!/usr/bin/env bash
set -euo pipefail
branch="${1:?}"
folder="${UPDATES:?}/${branch}"
export GIT_INDEX_FILE="${RUNNER_TEMP:?}/update-index"
export GIT_AUTHOR_NAME="github-actions[bot]" GIT_AUTHOR_EMAIL="41898282+github-actions[bot]@users.noreply.github.com"
export GIT_COMMITTER_NAME="${GIT_AUTHOR_NAME}" GIT_COMMITTER_EMAIL="${GIT_AUTHOR_EMAIL}"

refuse() {
  echo "::error title=Update refused::${branch@Q} is not published: $1"
  exit 1
}

if [[ ! ${branch} =~ ^(dx-update/[A-Za-z0-9._-]+|locks/refresh)$ ]] || ! git check-ref-format "refs/heads/${branch}"; then
  refuse "it is not the branch of an update."
fi
if jq -e '.close | strings' "${folder}/update.json" > /dev/null; then
  exit 0
fi
if ! title="$(jq -er '.title | strings | split("\n")[0]' "${folder}/update.json")"; then
  refuse "its update.json has no title."
fi
git read-tree HEAD
if ! answer="$(git apply --cached --whitespace=nowarn "${folder}/changes.patch" 2>&1)"; then
  refuse "its patch does not apply: ${answer@Q}"
fi
tree="$(git write-tree)"
allowed=0
reason="$(bash "${0%/*}/update_paths.sh" "${branch}" HEAD "${tree}")" || allowed=$?
case "${allowed}" in
  0) ;;
  3)
    echo "::warning title=Update needs a person::${branch}: ${reason} CI publishes no such change, so open its pull request with: dx update --pr --allow-major ${branch#dx-update/}"
    exit 3
    ;;
  *) refuse "${reason:-its changes could not be read.}" ;;
esac
commit="$(git commit-tree "${tree}" -p HEAD -m "${title}")"
git update-ref "refs/updates/${branch}" "${commit}"
