#!/usr/bin/env bash
set -euo pipefail
read -ra options <<< "--lockfile_mode=error ${BAZEL_CONFIG-} ${BB_ARGS-}"
exec bazel run "${options[@]}" //tools/prebuilt:release -- "$@" < /dev/null
