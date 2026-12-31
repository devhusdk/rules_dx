#!/usr/bin/env bash
set -euo pipefail
tag="${RELEASE_TAG:?}"
source_bundle="rules_dx-${tag#v}.tar.gz.intoto.jsonl"
errors="${RUNNER_TEMP:?}/release-view-errors"
if ! assets="$(gh release view "${tag}" --json assets --jq '.assets[].name' 2>"${errors}")"; then
  cat "${errors}" >&2
  if grep -Fq "release not found" "${errors}"; then
    echo "No release for ${tag}. Create the draft first (see RELEASING.md), then re-run this workflow with the tag." >&2
  fi
  exit 1
fi
if grep -Fxq "${source_bundle}" <<<"${assets}"; then
  gh release download "${tag}" --repo "${GITHUB_REPOSITORY:?}_prebuilts" --pattern dx-sha256sums.txt.sigstore.json --dir out
  for file in "${source_bundle}" "rules_dx-${tag#v}.docs.tar.gz.intoto.jsonl"; do
    if grep -Fxq "${file}" <<<"${assets}"; then
      gh release download "${tag}" --pattern "${file}" --dir out
    fi
  done
  echo "attest=false" >>"${GITHUB_OUTPUT:?}"
elif [[ ${GITHUB_REF:?} == "refs/tags/${tag}" ]]; then
  echo "attest=true" >>"${GITHUB_OUTPUT:?}"
else
  echo "Refusing to sign from ${GITHUB_REF}; dispatch with --ref ${tag}." >&2
  exit 1
fi
