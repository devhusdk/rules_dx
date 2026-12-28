#!/usr/bin/env bash
set -euo pipefail
while sleep 60; do
  date -u +%T
  sysctl -n vm.swapusage
  ps -axo rss=,pcpu=,comm= | sort -rn | head -4
done &
trap 'kill $!' EXIT
bazel build --config=release_cell --noshow_progress //tools/ci/producers:producers_bin
bin="$(bazel info --config=release_cell bazel-bin)"
"${bin}/tools/ci/producers/producers_bin" --release-cell "${RUNNER_TEMP:?}/cell-out"
