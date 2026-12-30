#!/usr/bin/env bash
set -euo pipefail
targets='//cuda/tests/conformance:greet //cuda/tests/fixtures/rdc:rdc_app'
bazel build $BAZEL_CONFIG $targets 2>&1 | tail -5
bazel aquery $BAZEL_CONFIG --output=jsonproto --noinclude_param_files "mnemonic('CudaCompile|CudaDeviceLink', deps(set($targets)))" > "$RUNNER_TEMP/a.json"
python tools/ci/probe.py "$(cygpath -w "$(bazel info $BAZEL_CONFIG execution_root)")" "$(cygpath -w "$RUNNER_TEMP/a.json")"
