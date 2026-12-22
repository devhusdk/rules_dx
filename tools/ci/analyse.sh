#!/usr/bin/env bash
set -euo pipefail
read -ra flags <<< "--lockfile_mode=error --//config:cross_tests ${BAZEL_CONFIG-} ${BB_ARGS-}"
exec "${BAZEL_BIN:-bazel}" build --nobuild --keep_going "${flags[@]}" //...
