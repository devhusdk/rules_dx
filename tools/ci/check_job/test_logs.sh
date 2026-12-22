#!/usr/bin/env bash
set -euo pipefail
logs="${RUNNER_TEMP:?}/test-logs"
mkdir -p "${logs}"
[[ -e bazel-testlogs ]] || exit 0
cd bazel-testlogs/
find -L . -name test.outputs -prune -o -name test.log -print0 | tar -chf - --null -T - | tar -xf - -C "${logs}"
