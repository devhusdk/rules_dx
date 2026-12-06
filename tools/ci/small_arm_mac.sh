#!/usr/bin/env bash
# The macos-15 arm64 runner has 7 GB: leave the JVM, local actions and nested Bazel room to coexist.
set -euo pipefail
if [[ "${RUNNER_OS:-}" != macOS || "${RUNNER_ARCH:-}" != ARM64 ]]; then
  exit 0
fi
{
  echo "common --notrack_incremental_state"
  echo "common --local_resources=memory=HOST_RAM*.2"
} >> user.bazelrc
echo "DX_NESTED_BAZEL_HEAP=1g" >> "${GITHUB_ENV:?}"
