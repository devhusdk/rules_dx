#!/usr/bin/env bash
set -euo pipefail
platform="${DX_PLATFORM:?}"
export CELL="dx-${platform/_/-}"
out="${RUNNER_TEMP:?}/evidence/release-cell"
status=0
bazel build --config=release_cell --noshow_progress //tools/ci/producers:producers_bin
bin="$(bazel info --config=release_cell bazel-bin)"
"${bin}/tools/ci/producers/producers_bin" --release-cell "${out}" || status=$?
cp "${RUNNER_TEMP}"/rebuilt-* "${out}/" 2> /dev/null || true
exit "${status}"
