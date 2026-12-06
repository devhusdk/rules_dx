#!/usr/bin/env bash
set -euo pipefail
state="${RUNNER_TEMP:?}/dx-free-disk"
apps="${DX_APPLICATIONS:-/Applications}"
case "${1:?}" in
  start)
    mkdir -p "${state}"
    (
      set +e
      (
        set -e
        df -h /
        developer="$(xcode-select -p)"
        keep="$(cd "${developer}/../.." && pwd -P)"
        (
          failed=0
          pids=()
          for app in "${apps}"/Xcode*.app; do
            [[ ! -L ${app} ]] || continue
            real="$(cd "${app}" 2> /dev/null && pwd -P)" || continue
            if [[ ${real} != "${keep}" ]]; then
              sudo rm -rf "${app}" &
              pids+=("$!")
            fi
          done
          for pid in ${pids[@]+"${pids[@]}"}; do
            wait "${pid}" || failed=1
          done
          find "${apps}" -maxdepth 1 -name 'Xcode*.app' -type l ! -exec test -e {} \; -exec sudo rm -f {} + || failed=1
          exit "${failed}"
        ) &
        xcode_pid=$!
        echo "${xcode_pid}" > "${state}/xcode.pid"
        failed=0
        if [[ -n ${ANDROID_HOME:-} ]]; then
          sudo rm -rf "${ANDROID_HOME}" &
          android_pid=$!
          wait "${android_pid}" || failed=1
        fi
        wait "${xcode_pid}" || failed=1
        echo "kept ${keep}"
        df -h /
        exit "${failed}"
      )
      echo "$?" > "${state}/status"
    ) > "${state}/log" 2>&1 < /dev/null &
    echo "$!" > "${state}/pid"
    until [[ -f ${state}/xcode.pid || -f ${state}/status ]]; do
      sleep 0.1
    done
    for var in ANDROID_HOME ANDROID_SDK_ROOT ANDROID_NDK ANDROID_NDK_HOME ANDROID_NDK_ROOT ANDROID_NDK_LATEST_HOME; do
      echo "${var}=" >> "${GITHUB_ENV:?}"
    done
    ;;
  wait-xcode)
    [[ -f ${state}/xcode.pid ]] || exit 0
    xcode="$(< "${state}/xcode.pid")"
    while kill -0 "${xcode}" 2> /dev/null; do
      sleep 1
    done
    ;;
  *)
    echo "usage: free_macos.sh start|wait-xcode" >&2
    exit 2
    ;;
esac
