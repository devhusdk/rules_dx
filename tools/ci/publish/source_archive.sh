#!/usr/bin/env bash
set -euo pipefail
tag="${RELEASE_TAG:?}"
source="${SOURCE_DIR:?}"
pins="${RUNNER_TEMP:?}/pins.bzl"
cp cli/prebuilt/pins.bzl "${pins}"
sums=(dx-sha256sums.txt dx-gazelle-sha256sums.txt dx-jar-sha256sums.txt dx-haskell-sha256sums.txt dx-tool-sha256sums.txt)
manifests=()
for manifest in "${sums[@]}"; do
  manifests+=(--manifest "${PWD}/out/${manifest}")
done
bazel run //tools/ci/fill_pins:fill_pins_bin -- "${tag}" "${manifests[@]}" --pins "${pins}" --repo "${GITHUB_REPOSITORY:?}" --platforms "${PLATFORMS:?}"
bazel run //deploy/private/release:source_archive -- "${tag}" "${CANDIDATE_COMMIT:?}" "${source}" --pins "${pins}"
cd out
mapfile -t files <files.list
for file in files.list "${files[@]}"; do
  case "${file}" in
  *.sigstore.json | *.spdx.json | *-pdb.zip | *.zip.sha256 | *.tar.gz.sha256) ;;
  dx-linux-*.tar.gz | dx-macos-*.tar.gz | dx-windows-*.zip) ;;
  *) cp "${file}" "${source}/" ;;
  esac
done
ls -l "${source}"
