#!/usr/bin/env bash
set -euo pipefail
state="${RUNNER_TEMP:?}/dx-free-disk"
apps="${DX_APPLICATIONS:-/Applications}"
trash="${DX_XCODE_TRASH:-${apps}/.dx-xcode-trash}"
lsregister="${DX_LSREGISTER:-/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister}"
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
          moved_all=1
          sudo mkdir -p "${trash}" || moved_all=0
          same_volume=0
          if [[ ${moved_all} == 1 ]]; then
            trash_volume="$(stat -f %d "${trash}")"
            apps_volume="$(stat -f %d "${apps}")"
            [[ ${trash_volume} != "${apps_volume}" ]] || same_volume=1
          fi
          for app in "${apps}"/Xcode*.app; do
            [[ ! -L ${app} ]] || continue
            real="$(cd "${app}" 2> /dev/null && pwd -P)" || continue
            if [[ ${real} != "${keep}" ]]; then
              doomed="${trash}/$(basename "${app}" .app).trash"
              if [[ ${same_volume} == 1 ]]; then
                if "${lsregister}" -u "${app}" && sudo mv "${app}" "${doomed}"; then
                  sudo taskpolicy -b nice -n 20 rm -rf "${doomed}" &
                  pids+=("$!")
                  continue
                fi
              fi
              moved_all=0
              sudo rm -rf "${app}" &
              pids+=("$!")
            fi
          done
          find "${apps}" -maxdepth 1 -name 'Xcode*.app' -type l ! -exec test -e {} \; -exec sudo rm -f {} + || failed=1
          [[ ${moved_all} == 0 ]] || touch "${state}/xcode.moved"
          for pid in ${pids[@]+"${pids[@]}"}; do
            wait "${pid}" || failed=1
          done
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
    until [[ -f ${state}/xcode.moved ]] || ! kill -0 "${xcode}" 2> /dev/null; do
      sleep 0.1
    done
    settled=0
    if [[ -f ${state}/xcode.moved ]]; then
      developer="$(xcode-select -p)"
      keep="$(cd "${developer}/../.." && pwd -P)"
      deadline=$((SECONDS + ${DX_XCODE_POLL_SECONDS:-30}))
      while ((SECONDS < deadline)) && kill -0 "${xcode}" 2> /dev/null; do
        listed="$("${lsregister}" -dump 2> /dev/null | awk '
          /^path:/ { path = $0; sub(/^path:[ \t]+/, "", path); sub(/ \(0x[0-9a-f]+\)$/, "", path); sub(/\/$/, "", path) }
          /^identifier:[ \t]+com\.apple\.dt\.Xcode([ \t]|$)/ { print path }
        ' | sort -u)" || listed=""
        if [[ ${listed} == "${keep}" ]]; then
          settled=1
          break
        fi
        sleep 0.5
      done
    fi
    while [[ ${settled} == 0 ]] && kill -0 "${xcode}" 2> /dev/null; do
      sleep 1
    done
    df -h /
    ;;
  *)
    echo "usage: free_macos.sh start|wait-xcode" >&2
    exit 2
    ;;
esac
