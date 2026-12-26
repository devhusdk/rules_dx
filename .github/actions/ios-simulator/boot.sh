#!/usr/bin/env bash
set -euo pipefail
runtime="${1:?usage: boot.sh <iOS version>}"
udid="$(xcrun simctl create "dx-template iPhone 16 iOS ${runtime}" "iPhone 16" "com.apple.CoreSimulator.SimRuntime.iOS-${runtime//./-}")"
xcrun simctl bootstatus "${udid}" -b
echo "common --@rules_dx//apple:simulator_runtime=${runtime}" >> user.bazelrc
echo "iOS ${runtime} simulator booted after ${SECONDS}s"
