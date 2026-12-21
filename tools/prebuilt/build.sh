#!/usr/bin/env bash
set -euo pipefail
read -ra options <<< "--lockfile_mode=error ${BAZEL_CONFIG-} ${BB_ARGS-}"
bazel test "${options[@]}" //tools/prebuilt:recipes_reproducible //tools/prebuilt:recipe_tests < /dev/null
exec bazel run "${options[@]}" //tools/prebuilt:stage -- "${1:?usage: build.sh <stage dir>}" < /dev/null
