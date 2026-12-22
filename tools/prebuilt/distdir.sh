#!/usr/bin/env bash
set -euo pipefail
export MSYS2_ARG_CONV_EXCL="*"
pins=cli/prebuilt/prebuilt.json
dir="${RUNNER_TEMP:?}/dx-prebuilt-distdir"
drafts="${dir}/drafts.txt"
if [[ ! -f ${drafts} ]]; then
  mkdir -p "${dir}"
  releases="${RUNNER_TEMP}/dx-prebuilt-releases.json"
  wanted="${RUNNER_TEMP}/dx-prebuilt-drafts.txt"
  : > "${wanted}"
  if ! jq -e '. == {}' "${pins}" > /dev/null; then
    api="repos/${GITHUB_REPOSITORY:?}/releases"
    gh api "${api}?per_page=100" --paginate \
      --jq '.[] | {tag: .tag_name, draft: .draft, assets: [.assets[] | select(.state == "uploaded") | {id, name}]}' > "${releases}"
    jq -rs --slurpfile pins "${pins}" '
      (map({key: .tag, value: .}) | from_entries) as $releases
      | $pins[0]
      | to_entries[]
      | .key as $tool
      | .value.release as $tag
      | ($releases[$tag] // error("cli/prebuilt/prebuilt.json names release \($tag), which this token cannot see; reading a draft takes contents: write")) as $release
      | select($release.draft)
      | .value.sha256
      | keys[] as $platform
      | $release.assets
      | map(select(.name | test("\\.(SOURCE|source\\.tar\\.gz|licenses\\.tar\\.gz)$") | not))
      | map(select(.name | gsub("-"; "_") + "." | contains("_\($platform).")))
      | .[0] // error("draft release \($tag) lacks the \($platform) asset of \($tool) that cli/prebuilt/prebuilt.json pins")
      | [.id, .name]
      | @tsv
    ' "${releases}" | tr -d '\r' > "${wanted}"
  fi
  while IFS=$'\t' read -r id name; do
    if ! gh api "${api}/assets/${id}" --header "Accept: application/octet-stream" > "${dir}/${name}" < /dev/null; then
      echo "::error::cannot download the draft asset ${name}" >&2
      exit 1
    fi
  done < "${wanted}"
  mv "${wanted}" "${drafts}"
fi
echo "common --distdir=${dir//\\//}" >> user.bazelrc
