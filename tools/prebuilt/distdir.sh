#!/usr/bin/env bash
set -euo pipefail
export MSYS2_ARG_CONV_EXCL="*"
pins=cli/prebuilt/prebuilt.json
dir="${RUNNER_TEMP:?}/dx-prebuilt-distdir"
drafts="${dir}/drafts.txt"
if [[ ! -f ${drafts} ]]; then
  mkdir -p "${dir}"
  wanted="${RUNNER_TEMP}/dx-prebuilt-drafts.txt"
  : > "${wanted}"
  if ! jq -e '. == {}' "${pins}" > /dev/null; then
    gh api "repos/${GITHUB_REPOSITORY:?}/releases?per_page=100" --paginate \
      --jq '.[] | {tag: .tag_name, draft: .draft, assets: [.assets[].name]}' \
      | jq -rs --slurpfile pins "${pins}" '
        (map({key: .tag, value: .}) | from_entries) as $releases
        | $pins[0][].release
        | . as $tag
        | $releases[$tag] // error("cli/prebuilt/prebuilt.json names release \($tag), which this token cannot see; reading a draft takes contents: write")
        | select(.draft)
        | .assets as $names
        | [$tag] + ($names | map(select(. as $name | $names | any(. as $binary | $name | startswith($binary + ".")) | not)))
        | @tsv
      ' | tr -d '\r' > "${wanted}"
  fi
  while IFS=$'\t' read -ra release; do
    patterns=()
    for name in "${release[@]:1}"; do
      patterns+=(--pattern "${name}")
    done
    gh release download "${release[0]}" --repo "${GITHUB_REPOSITORY:?}" --dir "${dir}" "${patterns[@]}" < /dev/null
  done < "${wanted}"
  mv "${wanted}" "${drafts}"
fi
echo "common --distdir=${dir//\\//}" >> user.bazelrc
