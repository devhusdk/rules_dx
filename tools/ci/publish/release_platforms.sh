#!/usr/bin/env bash
set -euo pipefail
hosts="$(jq -c '[.platforms | to_entries[] | select(.value.host) | .key]' platforms/platforms.json)"
released="$(jq -c '[.platforms | to_entries[] | select(.value.host and (.value | has("unreleased") | not)) | .key]' platforms/platforms.json)"
if [[ -n ${PUBLISHED_TAG-} ]]; then
  manifest="${RUNNER_TEMP:?}/published"
  gh release download "${PUBLISHED_TAG}" --repo "${GITHUB_REPOSITORY:?}_prebuilts" --pattern dx-sha256sums.txt --dir "${manifest}"
  platforms="$(jq -c --rawfile sums "${manifest}/dx-sha256sums.txt" '
    ($sums | split("\n") | map(split("  ")[1] // empty)) as $assets
    | map(select(("dx-" + sub("_"; "-")) as $cell | any($assets[]; . == $cell + ".tar.gz" or . == $cell + ".zip")))
  ' <<<"${hosts}")"
else
  excluded="$(jq -cR 'split(",") | map(gsub("^\\s+|\\s+$"; "")) | map(select(. != ""))' <<<"${EXCLUDE_PLATFORMS-}")"
  unknown="$(jq -r --argjson hosts "${hosts}" '. - $hosts | join(", ")' <<<"${excluded}")"
  if [[ -n ${unknown} ]]; then
    known="$(jq -r 'join(", ")' <<<"${hosts}")"
    echo "exclude_platforms names no release platform: ${unknown}. Release platforms: ${known}" >&2
    exit 1
  fi
  platforms="$(jq -c --argjson excluded "${excluded}" '. - $excluded' <<<"${released}")"
fi
if [[ ${platforms} == "[]" ]]; then
  echo "no platform is left to release" >&2
  exit 1
fi
glob="$(jq -r 'if length == 1 then .[0] else "{" + join(",") + "}" end' <<<"${platforms}")"
{
  echo "platforms=${platforms}"
  echo "glob=${glob}"
} >>"${GITHUB_OUTPUT:?}"
echo "release platforms: ${platforms}"
