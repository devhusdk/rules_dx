#!/usr/bin/env bash
set -euo pipefail
logs="${RUNNER_TEMP:?}/test-logs"
mkdir -p "${logs}"
if [[ -e bazel-testlogs ]]; then
  cd bazel-testlogs/
  find -L . -name test.outputs -prune -o -name test.log -print0 | tar -chf - --null -T - | (cd "${logs}" && tar -xf -)
fi
collected="$(find "${logs}" -name test.log -print -quit)"
if [[ -z "${collected}" ]]; then
  echo "No test logs to collect: no test wrote a test.log."
fi
