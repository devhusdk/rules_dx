#!/usr/bin/env bash
set -euo pipefail
tag="${RELEASE_TAG:?}"
name="rules_dx-${tag#v}"
archive="${RUNNER_TEMP:?}/archive"
mkdir -p "${archive}"
gh release download "${tag}" --repo "${GITHUB_REPOSITORY:?}" --pattern "${name}.tar.gz" --dir "${archive}"
tar -xzf "${archive}/${name}.tar.gz" -C "${archive}" "${name}/cli/prebuilt/pins.bzl"
bazel run //tools/ci/fill_pins:fill_pins_bin -- "${tag}" --check --pins "${archive}/${name}/cli/prebuilt/pins.bzl" --repo "${GITHUB_REPOSITORY}" --platforms "${PLATFORMS:?}"
