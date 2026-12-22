#!/usr/bin/env bash
set -euo pipefail
runtime="$(sed -nE 's/.*simulator_runtime=([0-9.]+).*/\1/p' <<< "${DX_FLAGS:?}")"
udid="$(xcrun simctl create "dx-template iPhone 16 iOS ${runtime}" "iPhone 16" "com.apple.CoreSimulator.SimRuntime.iOS-${runtime//./-}")"
xcrun simctl bootstatus "${udid}" -b
echo "iOS ${runtime} template booted after ${SECONDS}s"
