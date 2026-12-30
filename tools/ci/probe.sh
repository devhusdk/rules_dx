#!/usr/bin/env bash
set -euo pipefail
targets='//cuda/tests/conformance:greet //cuda/tests/fixtures/rdc:rdc_app'
flags='--//cc:target_compiler=msvc --@rules_cuda//cuda:copts=-DDX_PROBE_'"$GITHUB_RUN_ID"' --remote_download_outputs=all'
bazel build $BAZEL_CONFIG $flags $targets 2>&1 | tail -25
bazel aquery $BAZEL_CONFIG $flags --output=jsonproto --noinclude_param_files "mnemonic('CudaCompile|CudaDeviceLink', deps(set($targets)))" > "$RUNNER_TEMP/a.json"
python tools/ci/probe.py "$(cygpath -w "$(bazel info $BAZEL_CONFIG $flags execution_root)")" "$(cygpath -w "$RUNNER_TEMP/a.json")"
