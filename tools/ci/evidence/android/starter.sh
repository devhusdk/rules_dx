#!/usr/bin/env bash
set -euo pipefail
checkout="${PWD}"
evidence="${RUNNER_TEMP:?}/evidence"
sources="${checkout}/android/tests/fixtures/consumer_android"
fixture="${checkout}/android/tests/fixtures/rust_starter"
trap 'echo "rust-android-starter $?" >> "${evidence}/exit-codes.txt"' EXIT
bazel build --noshow_progress //cli/cli:dx
cp -L bazel-bin/cli/cli/dx "${RUNNER_TEMP}/dx"
cd "${RUNNER_TEMP}"
./dx init --apply --no-generate demo-app --workspace "${RUNNER_TEMP}"
mkdir -p demo-app/src demo-app/res/values
cp "${sources}/activity.c" demo-app/activity.c
cp "${sources}/src/lib.rs" demo-app/src/lib.rs
cp "${sources}/res/values/strings.xml" demo-app/res/values/strings.xml
files="$(cd "${fixture}" && find . -type f -name '*.fixture')"
while read -r file; do
  dest="demo-app/${file#./}"
  dest="${dest%.fixture}"
  mkdir -p "${dest%/*}"
  case "${dest}" in
  demo-app/MODULE.bazel | demo-app/.bazelrc)
    {
      printf '\n'
      cat "${fixture}/${file}"
    } >>"${dest}"
    ;;
  *) cp "${fixture}/${file}" "${dest}" ;;
  esac
done <<<"${files}"
cd demo-app
sed -i '/^archive_override($/,/^)$/d' MODULE.bazel
printf 'local_path_override(module_name = "rules_dx", path = "%s")\n' "${checkout}" >>MODULE.bazel
"${RUNNER_TEMP}/dx" generate --apply
bazel build --noshow_progress :demo-app_apk_file
bazel build --noshow_progress :demo-app_release_sign
bazel test --noshow_progress :demo-app_apk_check_test
adb -s emulator-5554 logcat -c
bazel run --noshow_progress :demo-app_apk -- --device emulator-5554
SECONDS=0
log=
while [[ ${log} != *'greeting=Hello from Rust on Android!'* ]]; do
  if ((SECONDS >= 60)); then
    echo "android: the starter greeting is absent from logcat after 60 s"
    exit 1
  fi
  sleep 1
  log="$(adb -s emulator-5554 logcat -d -s DxApp:I || true)"
done
echo "${log}" | tee "${evidence}/logcat-starter.txt"
