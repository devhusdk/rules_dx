#!/usr/bin/env bash
set -euo pipefail
dx=${DX_CHECK_BIN:-tools/dx}
read -ra scope <<< "${SCOPE-}"
read -ra options <<< "--lockfile_mode=error ${BAZEL_CONFIG-} ${BB_ARGS-} ${TESTS-} --keep_going"
export DX_LAUNCHER_BAZEL_FLAGS="${options[*]}"
exec "$dx" check ${scope[@]+"${scope[@]}"} -- "${options[@]}" < /dev/null
