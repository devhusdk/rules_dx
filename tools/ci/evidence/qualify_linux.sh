#!/usr/bin/env bash
set -euo pipefail
out="${RUNNER_TEMP:?}/evidence"
mkdir -p "${out}"
bazel run --noshow_progress //cc/private/tools/context:qualify -- --target //cc/tests/fixtures/compilation_db:probe_plain --output "${out}/qualify-custom-gcc.json" -- --extra_toolchains=//cc/tests/fixtures/custom_gcc:custom_gcc_x86_64 2>&1 | tee "${out}/qualify-custom-gcc.log"
