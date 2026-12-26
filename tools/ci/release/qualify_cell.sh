#!/usr/bin/env bash
set -euo pipefail
bazel build --config=release_cell --noshow_progress //tools/ci/producers:producers_bin
bin="$(bazel info --config=release_cell bazel-bin)"
"${bin}/tools/ci/producers/producers_bin" --release-cell "${RUNNER_TEMP:?}/cell-out"
