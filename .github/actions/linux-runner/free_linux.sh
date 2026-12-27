#!/usr/bin/env bash
set -euo pipefail
state="${RUNNER_TEMP:?}/dx-free-disk"
mkdir -p "${state}"
(
  set +e
  (
    set -e
    df -h /
    sudo rm -rf /usr/local/lib/android /usr/share/dotnet /opt/ghc /usr/local/.ghcup /opt/hostedtoolcache/CodeQL /usr/share/swift /usr/local/share/boost /opt/microsoft /usr/local/share/powershell /usr/local/julia /usr/local/graalvm /usr/local/share/chromium /opt/az /usr/share/miniconda /usr/lib/google-cloud-sdk /usr/local/lib/node_modules /opt/hostedtoolcache/Python /opt/hostedtoolcache/PyPy /opt/hostedtoolcache/Ruby /opt/hostedtoolcache/go /opt/hostedtoolcache/node /usr/share/az_* /usr/local/share/vcpkg /opt/pipx /usr/local/aws-cli /usr/local/aws-sam-cli /opt/google /usr/lib/firefox
    if command -v docker >/dev/null; then
      sudo docker image prune --all --force
    fi
    df -h /
  )
  echo "$?" >"${state}/status"
) >"${state}/log" 2>&1 </dev/null &
echo "$!" >"${state}/pid"
for var in ANDROID_HOME ANDROID_SDK_ROOT ANDROID_NDK ANDROID_NDK_HOME ANDROID_NDK_ROOT ANDROID_NDK_LATEST_HOME; do
  echo "${var}=" >>"${GITHUB_ENV:?}"
done
