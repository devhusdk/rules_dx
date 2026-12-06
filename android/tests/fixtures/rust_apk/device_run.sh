#!/bin/sh
set -u
if [ "$#" -ne 2 ]; then
    echo "usage: device_run.sh <serial> <evidence_dir>" >&2
    exit 2
fi
serial="$1"
if [ "${serial}" != "emulator-5554" ]; then
    echo "device_run: the fixture launchers name emulator-5554, got ${serial}" >&2
    exit 2
fi
root="${BUILD_WORKSPACE_DIRECTORY:-$(pwd)}"
cd "${root}" || exit 2
DX="$(command -v dx)" || { echo "device_run: dx is not on PATH" >&2; exit 2; }
if [ ! -x "${DX}" ]; then
    echo "device_run: run from the repository root" >&2
    exit 2
fi
mkdir -p "$2" || exit 2
evidence="$(cd "$2" && pwd)"
ADB="$(command -v "${ADB:-adb}")" || { echo "device_run: no adb executable ${ADB:-adb}" >&2; exit 127; }
export ADB
BAZEL="${BAZEL:-bazel}"
pkg="//android/tests/fixtures/rust_apk"
app="com.example.dxrustapk"
custom="org.example.custom.dxrustapk"
bytes=30
failed=0
: > "${evidence}/exit-codes.txt"

step() {
    name="$1"
    echo "== ${name}"
    (
        set -e
        case "${name}" in
            no-effect) no_effect ;;
            default-app) default_app ;;
            custom-app) custom_app ;;
            apk-set) apk_set_app ;;
            *) exit 2 ;;
        esac
    ) > "${evidence}/${name}.log" 2>&1
    code="$?"
    cat "${evidence}/${name}.log"
    echo "${name} ${code}" >> "${evidence}/exit-codes.txt"
    if [ "${code}" -ne 0 ]; then
        echo "== ${name} failed with ${code}"
        failed=1
    fi
}

device() {
    "${ADB}" -s "${serial}" "$@"
}

wait_log() {
    want="$1"
    count="$2"
    waited=0
    while [ "${waited}" -lt 60 ]; do
        seen="$("${ADB}" -s "${serial}" logcat -d -s DxRustApk:I 2>/dev/null | grep -c -- "${want}" || true)"
        if [ "${seen:-0}" -ge "${count}" ]; then
            echo "device_run: saw ${want} x${seen}"
            return 0
        fi
        sleep 1
        waited=$((waited + 1))
    done
    echo "device_run: logcat shows '${want}' fewer than ${count} times after 60 s" >&2
    return 1
}

wait_focus() {
    waited=0
    while [ "${waited}" -lt 60 ]; do
        if "${ADB}" -s "${serial}" shell dumpsys window 2>/dev/null | grep mCurrentFocus | grep -q -- "$1"; then
            echo "device_run: $1 has window focus"
            return 0
        fi
        sleep 1
        waited=$((waited + 1))
    done
    echo "device_run: $1 has no window focus after 60 s, sending input anyway" >&2
}

send_until() {
    want="$1"
    shift
    waited=0
    while [ "${waited}" -lt 60 ]; do
        device "$@"
        sleep 2
        if "${ADB}" -s "${serial}" logcat -d -s DxRustApk:I 2>/dev/null | grep -q -- "${want}"; then
            echo "device_run: saw ${want} after $((waited / 2 + 1)) sends"
            return 0
        fi
        waited=$((waited + 2))
    done
    echo "device_run: logcat never showed '${want}' after 60 s of sends" >&2
    device shell dumpsys window windows > "${evidence}/window-$$.txt" 2>&1
    device shell dumpsys input > "${evidence}/input-$$.txt" 2>&1
    return 1
}

not_installed() {
    if "${ADB}" -s "${serial}" shell pm path "$1" 2>&1 | grep -q '^package:'; then
        echo "device_run: $1 is installed before any explicit run" >&2
        return 1
    fi
    echo "device_run: $1 is not installed"
}

no_release_signing() {
    stamp="$1"
    log="$2"
    if grep -n 'dx-android-sign:' "${log}" >&2; then
        echo "device_run: a dx command ran a release signing launcher" >&2
        return 1
    fi
    out_base="$("${BAZEL}" info output_base)"
    : > "${evidence}/no-effect-files.txt"
    find "${root}" -xdev -newer "${stamp}" -type f \( -name '*.idsig' -o -name '*.apk' -o -name '*.aab' \) \
        ! -path "${evidence}/*" >> "${evidence}/no-effect-files.txt"
    find -H "${out_base}/execroot" -newer "${stamp}" -type f -name '*.idsig' >> "${evidence}/no-effect-files.txt"
    find -H "${out_base}/execroot" -newer "${stamp}" -type f -name test.log -path '*/testlogs/*' \
        -exec grep -l 'dx-android-sign:' {} + >> "${evidence}/no-effect-files.txt" || true
    if [ -s "${evidence}/no-effect-files.txt" ]; then
        echo "device_run: release signing left files behind:" >&2
        cat "${evidence}/no-effect-files.txt" >&2
        return 1
    fi
    echo "device_run: no release signing ran and no signed APK, AAB or .idsig appeared"
}

no_effect() {
    unset DX_SIGN_APK DX_SIGN_AAB DX_SIGN_KEYSTORE DX_SIGN_STORE_PASS_FILE DX_SIGN_KEY_PASS_FILE DX_SIGN_KEY_ALIAS DX_SIGN_OUT
    stamp="${evidence}/no-effect.stamp"
    log="${evidence}/no-effect-dx.txt"
    : > "${stamp}"
    sleep 1
    rc=0
    {
        "${DX}" build "${pkg}:app_apk_file" "${pkg}:custom_apk_file" || rc=1
        "${DX}" test "${pkg}:inspect_apk_test" "${pkg}:inspect_custom_apk_test" || rc=1
        "${DX}" check "${pkg}/..." || echo "device_run: dx check exited $?"
    } > "${log}" 2>&1
    cat "${log}"
    [ "${rc}" -eq 0 ]
    no_release_signing "${stamp}" "${log}"
    not_installed "${app}"
    not_installed "${custom}"
}

drive_app() {
    out="$1"
    wait_log "lifecycle=resume" 1
    wait_focus "${app}"
    send_until "input=touch" shell 'input touchscreen tap 200 400; input touchscreen swipe 200 400 210 410 150'
    send_until "input=key" shell input keyevent KEYCODE_ENTER
    device shell input keyevent KEYCODE_HOME
    wait_log "lifecycle=stop" 1
    "${DX}" run "${pkg}:start"
    wait_log "lifecycle=resume" 2
    "${DX}" run "${pkg}:log" > "${out}"
    "${DX}" run "${pkg}:device_check" -- logcat "${out}" "${bytes}"
}

default_app() {
    device logcat -c
    "${DX}" run "${pkg}:install" "${pkg}:start"
    drive_app "${evidence}/logcat-default.txt"
}

custom_app() {
    device logcat -c
    "${DX}" run "${pkg}:install_custom" "${pkg}:start_custom"
    wait_log "asset=ok" 1
    device shell dumpsys package "${custom}" > "${evidence}/dumpsys-custom.txt"
    "${DX}" run "${pkg}:device_check" -- package "${evidence}/dumpsys-custom.txt" "${custom}" 7 33 x86_64 \
        android.permission.VIBRATE android.permission.ACCESS_NETWORK_STATE
    device logcat -d -s DxRustApk:I > "${evidence}/logcat-custom.txt"
    grep "asset=ok name=message.txt bytes=${bytes}" "${evidence}/logcat-custom.txt"
}

apk_set_app() {
    device logcat -c
    "${DX}" run "${pkg}:install_set" "${pkg}:start"
    drive_app "${evidence}/logcat-set.txt"
}

record() {
    echo "== $1"
    shift
    "$@" 2>&1 || echo "(exit $?)"
}

versions() {
    {
        record uname uname -a
        record os-release cat /etc/os-release
        record bazel "${BAZEL}" version
        record adb "${ADB}" version
        record emulator sed -n 's/^Pkg.Revision=//p' "${ANDROID_HOME:-}/emulator/source.properties"
        record sdkmanager "${SDKMANAGER:-sdkmanager}" --list_installed
        for prop in ro.build.version.release ro.build.version.sdk ro.product.cpu.abi ro.build.fingerprint; do
            record "${prop}" device shell getprop "${prop}"
        done
        echo "x86_64 only; arm64-v8a lib not executed"
    } > "${evidence}/versions.txt"
}

versions
step no-effect
step default-app
step custom-app
step apk-set
cat "${evidence}/exit-codes.txt"
exit "${failed}"
