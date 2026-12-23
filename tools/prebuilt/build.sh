#!/usr/bin/env bash
set -euo pipefail
read -ra options <<< "--lockfile_mode=error ${BAZEL_CONFIG-} ${BB_ARGS-}"
bazel test "${options[@]}" //tools/prebuilt:recipes //tools/prebuilt:recipe_tests < /dev/null
bazel test "${options[@]}" --disk_cache= --noremote_accept_cached --noremote_upload_local_results //tools/prebuilt:recipes_reproducible < /dev/null
exec bazel run "${options[@]}" //tools/prebuilt:stage -- "${1:?usage: build.sh <stage dir>}" < /dev/null
