#!/usr/bin/env bash
set -euo pipefail
cache=()
if [[ -n ${BB_ARGS-} ]]; then
  read -ra cache <<< "${BAZEL_CONFIG:?} ${BB_ARGS}"
fi
exec bazel run --noshow_progress ${cache[@]+"${cache[@]}"} //tools/ci/producers:producers_bin -- --evidence-inputs
