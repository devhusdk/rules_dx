#!/usr/bin/env bash
set -euo pipefail
bazel build --noshow_progress //tools/ci/producers:producers_bin
bin="$(bazel info bazel-bin)"
"${bin}/tools/ci/producers/producers_bin" --release-cell "${RUNNER_TEMP:?}/cell-out"
