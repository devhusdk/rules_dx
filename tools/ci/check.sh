#!/usr/bin/env bash
set -euo pipefail
dx=${DX_CHECK_BIN:-tools/dx}
read -ra scope <<< "${SCOPE-}"
read -ra build <<< "--lockfile_mode=error ${BAZEL_CONFIG-} ${BB_ARGS-}"
read -ra select <<< "${TESTS-} --keep_going"
export DX_LAUNCHER_BAZEL_FLAGS="${build[*]}"
exec "$dx" check ${scope[@]+"${scope[@]}"} -- "${build[@]}" "${select[@]}" < /dev/null
