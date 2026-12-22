#!/usr/bin/env bash
set -euo pipefail
branch="${1:?}"
base="${BASE:?}"
repo="${GH_REPO:?}"
record="${UPDATES:?}/${branch}/update.json"
body="${RUNNER_TEMP:?}/update-body"
open="$(gh pr list --head "${branch}" --base "${base}" --state open --json number,isCrossRepository --jq 'map(select(.isCrossRepository | not)) | .[0].number // empty')"
if comment="$(jq -er '.close | strings' "${record}")"; then
  if [[ -n ${open} ]]; then
    gh pr close "${open}" --delete-branch --comment "${comment}"
  fi
  exit 0
fi
commit="$(git rev-parse "refs/updates/${branch}")"
remote="$(git ls-remote origin "refs/heads/${branch}")"
old="${remote%%[[:space:]]*}"
sha="${commit}"
published=""
if [[ -n ${old} ]]; then
  git fetch --no-tags --depth=2 origin "refs/heads/${branch}"
  published="$(git rev-parse "FETCH_HEAD^{tree}" "FETCH_HEAD^@")"
fi
update="$(git rev-parse "${commit}^{tree}" "${commit}^")"
if [[ ${published} == "${update}" ]]; then
  sha="$(git rev-parse FETCH_HEAD)"
  echo "${branch} already holds this update."
else
  git push --force-with-lease="refs/heads/${branch}:${old}" origin "${commit}:refs/heads/${branch}"
fi
title="$(git show --no-patch --format=%s "${commit}")"
jq -r '.body' "${record}" > "${body}"
request=("repos/${repo}/pulls" -f "base=${base}" -f "head=${branch}")
if [[ -n ${open} ]]; then
  request=(-X PATCH "repos/${repo}/pulls/${open}")
fi
number="$(gh api "${request[@]}" -f "title=${title}" -F "body=@${body}" --jq .number)"
echo "${branch} is pull request #${number}."
if jq -e '.merge == true' "${record}" > /dev/null; then
  jq -nc --argjson number "${number}" --arg sha "${sha}" '$ARGS.named' >> "${MERGES:?}"
fi
