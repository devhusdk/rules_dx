#!/usr/bin/env bash
set -euo pipefail
t=//rust/tests/fixtures/clippy_long_type:long_type_diagnostics
read -ra options <<<"${BAZEL_CONFIG-}"
bazel build "${options[@]}" --remote_download_outputs=all "$t"
bazel aquery "${options[@]}" --output=jsonproto "mnemonic(Clippy, deps($t))" >"$RUNNER_TEMP/aq.json"
bazel build "${options[@]}" --noremote_accept_cached --action_env=PROBE="$GITHUB_RUN_ID" --remote_download_outputs=all "$t"
bazel aquery "${options[@]}" --action_env=PROBE="$GITHUB_RUN_ID" --output=jsonproto "mnemonic(Clippy, deps($t))" >"$RUNNER_TEMP/aq.json"
find -L bazel-bin/rust/tests/fixtures/clippy_long_type -name '*.rmeta' -exec sha256sum {} +
python -I tools/ci/probe.py "$RUNNER_TEMP/aq.json"
d=@@+dx_pins+dx_d_dscanner//:dscanner
bazel build "${options[@]}" --noremote_accept_cached --action_env=PROBE="$GITHUB_RUN_ID" --remote_download_outputs=all "$d"
bazel aquery "${options[@]}" --action_env=PROBE="$GITHUB_RUN_ID" --output=jsonproto "mnemonic(Dcompile, $d)" >"$RUNNER_TEMP/d.json"
python -I tools/ci/probe_d.py "$RUNNER_TEMP/d.json"
