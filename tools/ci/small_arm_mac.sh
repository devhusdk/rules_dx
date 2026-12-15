#!/usr/bin/env bash
set -euo pipefail
if [[ "${RUNNER_OS:-}" != macOS || "${RUNNER_ARCH:-}" != ARM64 ]]; then
  exit 0
fi
{
  echo "common --notrack_incremental_state"
  echo "cquery --track_incremental_state"
  echo "aquery --track_incremental_state"
  echo "common --local_resources=memory=HOST_RAM*.2"
  echo "startup --host_jvm_args=-Xmx4g"
  echo "startup --host_jvm_args=-XX:+UseCompactObjectHeaders"
} >> user.bazelrc
echo "DX_NESTED_BAZEL_HEAP=1g" >> "${GITHUB_ENV:?}"
