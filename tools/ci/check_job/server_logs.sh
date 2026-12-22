#!/usr/bin/env bash
set -euo pipefail
logs="${RUNNER_TEMP:?}/bazel-server-logs"
mkdir -p "${logs}"
base="$(cat "${RUNNER_TEMP}/dx-output-base")"
for log in "${base}/server/jvm.out" "${base}"/java.log.*; do
  if [[ -f ${log} ]]; then
    cp "${log}" "${logs}/"
  fi
done
