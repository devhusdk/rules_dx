#!/usr/bin/env bash
set -euo pipefail
scripts="$(realpath "$0")"
scripts="${scripts%/*}"
version="${RELEASE_TAG:?}"
version="${version#v}"
bash "${scripts}/check_sums.sh" out
for file in "rules_dx-${version}.tar.gz" "rules_dx-${version}.tar.gz.sha256" "rules_dx-${version}.docs.tar.gz" source.json files.list; do
  if [[ ! -s out/${file} ]]; then
    echo "want a non-empty out/${file}" >&2
    exit 1
  fi
done
if [[ ! -f out/dx-prebuilt-sha256sums.txt ]]; then
  echo "want out/dx-prebuilt-sha256sums.txt" >&2
  exit 1
fi
