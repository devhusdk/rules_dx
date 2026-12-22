#!/usr/bin/env bash
set -euo pipefail
evidence="${RUNNER_TEMP:?}/evidence"
device() {
  adb -s emulator-5554 "$@"
}
wait_for() {
  local wanted=$1
  shift
  local seen=
  SECONDS=0
  while [[ ${seen} != *"${wanted}"* ]] && ((SECONDS < 60)); do
    sleep 1
    seen="$("$@" || true)"
  done
}
focus() {
  device shell dumpsys window | sed -n '/mCurrentFocus/p'
}
log() {
  device logcat -d -s DxSharedTasks:I
}
device logcat -c
bazel run --noshow_progress //examples/shared-rust:install
bazel run --noshow_progress //examples/shared-rust:start
wait_for com.example.dxsharedtasks focus
wait_for lifecycle=resume log
device shell dumpsys window | grep -E 'mCurrentFocus|mFocusedApp' | tee "${evidence}/focus-shared-rust.txt"
device shell input touchscreen swipe 200 400 200 400 200
wait_for input=touch log
device shell input touchscreen swipe 200 400 200 400 200
device shell input keyevent KEYCODE_ENTER
wait_for input=key log
device shell input keyevent KEYCODE_BACK
wait_for lifecycle=destroy log
log | tee "${evidence}/logcat-shared-rust.txt"
sh rust/tests/fixtures/shared_rust_checks/check_lifecycle.sh "${evidence}/logcat-shared-rust.txt"
