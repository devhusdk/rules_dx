#!/usr/bin/env bash
set -euo pipefail
image="system-images;android-${DX_ANDROID_API:?};google_apis;${DX_ANDROID_ABI:?}"
tools="${ANDROID_HOME:?}/cmdline-tools/latest/bin"
emulator="${ANDROID_HOME}/emulator/emulator"
evidence="${RUNNER_TEMP:?}/evidence"
export ANDROID_AVD_HOME="${RUNNER_TEMP}/avd"
sudo apt-get update
sudo apt-get install -y libpulse0
yes | "${tools}/sdkmanager" --licenses > /dev/null || true
"${tools}/sdkmanager" --install platform-tools emulator "${image}" > /dev/null
echo "${ANDROID_HOME}/platform-tools" >> "${GITHUB_PATH:?}"
mkdir -p "${evidence}" "${ANDROID_AVD_HOME}"
echo no | "${tools}/avdmanager" create avd --force -n dx -k "${image}"
avds="$("${emulator}" -list-avds)"
if ! grep -qx dx <<< "${avds}"; then
  echo "android: the dx AVD was not created"
  ls -la "${ANDROID_AVD_HOME}" "${HOME}/.android" 2>&1
  exit 1
fi
nohup "${emulator}" -avd dx -port 5554 -no-window -no-audio -no-boot-anim -no-snapshot \
  -gpu swiftshader_indirect > "${evidence}/emulator.log" 2>&1 &
"${ANDROID_HOME}/platform-tools/adb" start-server
