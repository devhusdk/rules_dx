#!/usr/bin/env bash
set -euo pipefail
read -ra options <<<"${BAZEL_CONFIG-}"
for t in swift d_dockerfile_ruby; do
  bazel test "${options[@]}" --test_timeout=2400 --nocache_test_results --test_output=all "//tools/testing/consumer:${t}_fetch_guard_test" || true
  python -I tools/ci/probe_n.py V:/dx-nested || true
done
