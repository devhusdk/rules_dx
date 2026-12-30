#!/usr/bin/env bash
set -euo pipefail
read -ra options <<<"${BAZEL_CONFIG-}"
root="$(bazel info execution_root)"
t=//rust/tests/fixtures/clippy_long_type:clippy_diagnostics_identical_test
bazel test "${options[@]}" --remote_download_outputs=all --noremote_accept_cached --action_env=PROBE="$GITHUB_RUN_ID" --test_env=DX_PROBE_DUMP="D:/replays.json" "$t" || true
tail -n 30 bazel-testlogs/rust/tests/fixtures/clippy_long_type/clippy_diagnostics_identical_test/test.log || true
python -I tools/ci/probe.py D:/replays.json "$root" || true
d=@@+dx_pins+dx_d_dscanner//:dscanner
bazel build "${options[@]}" --noremote_accept_cached --action_env=PROBE="$GITHUB_RUN_ID" --remote_download_outputs=all "$d" || true
bazel aquery "${options[@]}" --action_env=PROBE="$GITHUB_RUN_ID" --output=jsonproto "mnemonic(Dcompile, $d)" >"$RUNNER_TEMP/d.json"
python -I tools/ci/probe_d.py "$RUNNER_TEMP/d.json" "$root"
