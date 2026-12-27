#!/usr/bin/env bash
set -euo pipefail
out="${RUNNER_TEMP:?}/evidence"
mkdir -p "${out}"
bazel run --noshow_progress //cc/private/tools/context:qualify -- --target //cc/tests/fixtures/compilation_db:probe_plain --compiler gcc --output "${out}/qualify-gcc.json" 2>&1 | tee "${out}/qualify-gcc.log"
