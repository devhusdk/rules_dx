#!/usr/bin/env bash
set -euo pipefail
bazel="${BAZEL_BIN:-bazel}"
read -ra flags <<< "--lockfile_mode=error --//config:cross_tests ${BAZEL_CONFIG-} ${BB_ARGS-}"
status=0
"${bazel}" build --nobuild --keep_going "${flags[@]}" //... || status=$?
"${bazel}" run "${flags[@]}" //cli/cli:dx -- typecheck rust -- --nobuild "${flags[@]}" || status=$?
exit "${status}"
