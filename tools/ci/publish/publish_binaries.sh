#!/usr/bin/env bash
set -euo pipefail
tag="${RELEASE_TAG:?}"
repo="${GITHUB_REPOSITORY:?}"
prebuilts="${repo}_prebuilts"
errors="${RUNNER_TEMP:?}/release-view-errors"
ruleset_draft="$(gh release view "${tag}" --repo "${repo}" --json isDraft --jq .isDraft)"
export GH_TOKEN="${PREBUILTS_TOKEN:?}"
if draft="$(gh release view "${tag}" --json isDraft --jq .isDraft --repo "${prebuilts}" 2>"${errors}")"; then
  if [[ ${ruleset_draft} != true ]]; then
    echo "${repo} ${tag} is published, so the files of ${prebuilts} ${tag} stay as they are."
    exit 0
  fi
  cleanup=()
  if [[ ${draft} != true ]]; then
    cleanup=(--cleanup-tag)
  fi
  gh release delete "${tag}" --yes ${cleanup[@]+"${cleanup[@]}"} --repo "${prebuilts}"
elif ! grep -Fq "release not found" "${errors}"; then
  cat "${errors}" >&2
  exit 1
fi
mapfile -t paths <"${RUNNER_TEMP}/binaries.txt"
gh release create "${tag}" --draft --latest=false --title "rules_dx ${tag}" \
  --notes "Prebuilt binaries of https://github.com/${repo}/releases/tag/${tag}" "${paths[@]}" --repo "${prebuilts}"
gh release edit "${tag}" --draft=false --latest=false --repo "${prebuilts}"
