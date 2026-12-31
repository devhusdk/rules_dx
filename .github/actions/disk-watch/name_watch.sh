#!/usr/bin/env bash
set -euo pipefail
case "${RUNNER_OS:?}" in
Windows)
  action=$(cygpath -m "${ACTION_PATH:?}")
  base=D:/_bazel
  cache=D:/_bazel-repo
  nested=D:/dx-nested
  ;;
*)
  action=${ACTION_PATH:?}
  base=${HOME:?}/.bazel
  cache=${HOME}/.cache/bazel
  nested=/var/tmp/dx-nested
  ;;
esac
{
  echo "DX_DISK_WATCH=${action}/../../../tools/ci/disk_watch.sh"
  echo "DX_DISK_WATCH_PATHS=${base}/external ${base}/execroot/_main/bazel-out ${cache} ${nested} ${base}/sandbox"
} >>"${GITHUB_ENV:?}"
