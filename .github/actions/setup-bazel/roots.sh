#!/usr/bin/env bash
set -euo pipefail

avail() { df --output=avail -k "$1" | tail -n 1; }

output_base=""
user_root=""
temp=""
case "${RUNNER_OS:?}" in
Windows)
  drive="${DX_BAZEL_DRIVE:-D:}"
  user_root="${drive}/bz"
  contents="${drive}/dx-repo-contents"
  nested="${drive}/dx-nested"
  temp="${drive}/dx-temp"
  ;;
*)
  contents="${RUNNER_TEMP:?}/dx-repo-contents"
  nested=/var/tmp/dx-nested
  if [[ ${RUNNER_OS} == Linux && ${FREE_DISK:?} == true ]]; then
    df -h / /mnt 2>/dev/null || df -h /
    temp_free="$(avail "${RUNNER_TEMP}")"
    mnt_free=0
    if mountpoint -q /mnt; then
      mnt_free="$(avail /mnt)"
    fi
    if ((mnt_free > temp_free)); then
      owner="$(id -u)"
      group="$(id -g)"
      sudo mkdir -p /mnt/dx
      sudo chown "${owner}:${group}" /mnt/dx
      output_base=/mnt/dx/output_base
      user_root=/mnt/dx/bazel
      contents=/mnt/dx/dx-repo-contents
    fi
  fi
  ;;
esac
if [[ ${LOCAL_REPO_CONTENTS_CACHE:?} != true ]]; then
  contents=""
fi
for dir in ${contents:+"${contents}"} "${nested}" ${temp:+"${temp}"}; do
  if [[ ${RUNNER_OS} == Windows ]]; then
    dir="$(cygpath -u "${dir}")"
  fi
  mkdir -p "${dir}"
done
{
  if [[ ${LOCAL_CACHE:?} != true ]]; then
    echo "common --repository_cache="
  fi
  echo "common --repo_contents_cache=${contents}"
  echo "common --noexperimental_check_external_repository_files"
  echo "test --sandbox_writable_path=${nested}"
  # Why: sandbox setup was a quarter of TestRunner time on Linux runners; a tmpfs halves it.
  if [[ ${RUNNER_OS} == Linux ]]; then
    echo "test --sandbox_base=/dev/shm"
  fi
  if [[ ${RUNNER_OS} == Windows ]]; then
    echo "build:windows --test_env=DX_NESTED_SHARED=${nested}"
  fi
} >>user.bazelrc
if [[ ${RUNNER_OS} == Linux ]]; then
  echo "DX_DISK_WATCH_PATHS=${user_root:-${HOME}/.cache/bazel} ${contents:+${contents} }${nested}" >>"${GITHUB_ENV:?}"
fi
if [[ -n ${temp} ]]; then
  printf '%s\n' "TEMP=${temp//\//\\}" "TMP=${temp//\//\\}" >>"${GITHUB_ENV:?}"
fi
{
  echo "nested=${nested}"
  echo "output-base=${output_base}"
  echo "user-root=${user_root}"
} >>"${GITHUB_OUTPUT:?}"
