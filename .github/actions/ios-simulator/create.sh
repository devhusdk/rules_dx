#!/usr/bin/env bash
set -euo pipefail
runtime="${1:-18.5}"
xcrun simctl create "dx-template iPhone 16 iOS ${runtime}" "iPhone 16" "com.apple.CoreSimulator.SimRuntime.iOS-${runtime//./-}"
echo "common --@rules_dx//apple:simulator_runtime=${runtime}" >>user.bazelrc
echo "iOS ${runtime} simulator created after ${SECONDS}s"
if [[ "${2:-}" == X64 ]]; then
  # Why: a first boot on an Intel runner takes longer than a test may run.
  xcrun simctl bootstatus "dx-template iPhone 16 iOS ${runtime}" -b >/dev/null
  echo "iOS ${runtime} simulator booted after ${SECONDS}s"
fi
