#!/usr/bin/env bash
set -euo pipefail
evidence="${RUNNER_TEMP:?}/evidence"
sdk="${ANDROID_HOME:?}"
timeout 600 adb -s emulator-5554 wait-for-device
SECONDS=0
booted=
while [[ ${booted} != 1 ]]; do
  if ((SECONDS >= 600)); then
    echo "android: emulator-5554 did not boot within 600 s"
    tail -n 50 "${evidence}/emulator.log"
    exit 1
  fi
  sleep 5
  booted="$(adb -s emulator-5554 shell getprop sys.boot_completed 2> /dev/null | tr -d '\r' || true)"
done
for scale in window_animation_scale transition_animation_scale animator_duration_scale; do
  adb -s emulator-5554 shell settings put global "${scale}" 0
done
adb -s emulator-5554 shell input keyevent KEYCODE_WAKEUP
adb -s emulator-5554 shell wm dismiss-keyguard
{
  lsb_release -d
  uname -m
  sed -n 's/^Pkg.Revision=/emulator /p' "${sdk}/emulator/source.properties"
  adb version
  "${sdk}/cmdline-tools/latest/bin/sdkmanager" --list_installed
  for prop in ro.build.version.sdk ro.product.cpu.abi ro.product.cpu.abilist; do
    value="$(adb -s emulator-5554 shell getprop "${prop}" | tr -d '\r')"
    echo "${prop}=${value}"
  done
} 2>&1 | tee "${evidence}/android-versions.txt" || true
