#!/usr/bin/env bash
set -euo pipefail
symlinks=()
case "${RUNNER_OS:?}" in
  Windows)
    d_drive="${DX_WINDOWS_MOUNTS:+${DX_WINDOWS_MOUNTS}/d}"
    if [[ -d "${d_drive:-D:/}" ]]; then
      root=D:/bz
    else
      root=C:/bz
    fi
    root_option="startup:windows"
    case "${WINDOWS_SYMLINKS:?}" in
      on) symlinks=("startup:windows --windows_enable_symlinks") ;;
      off)
        symlinks=(
          "startup:windows --nowindows_enable_symlinks"
          "build --test_env=DX_WINDOWS_SYMLINKS=off"
        )
        ;;
      *)
        echo "windows-symlinks must be on or off, got '${WINDOWS_SYMLINKS}'" >&2
        exit 1
        ;;
    esac
    rcs=("${HOME}/.bazelrc" "$(cygpath -u "${USERPROFILE:?}")/.bazelrc")
    ;;
  *)
    root="${DISK_ROOT:+${DISK_ROOT}/bazel}"
    root_option="startup"
    rcs=("${HOME}/.bazelrc")
    ;;
esac
done_rcs=()
for rc in "${rcs[@]}"; do
  for seen in ${done_rcs[@]+"${done_rcs[@]}"}; do
    if [[ "${rc}" -ef "${seen}" ]]; then
      continue 2
    fi
  done
  done_rcs+=("${rc}")
  kept="$(grep -v '^startup --output_base=' "${rc}" || true)"
  {
    if [[ -n "${kept}" ]]; then
      printf '%s\n' "${kept}"
    fi
    if [[ -n "${root}" ]]; then
      echo "${root_option} --output_user_root=${root}"
    fi
    for line in ${symlinks[@]+"${symlinks[@]}"}; do
      echo "${line}"
    done
    if [[ "${REMOTE_REPO_CONTENTS_CACHE:-}" == true ]]; then
      echo "startup --experimental_remote_repo_contents_cache"
    fi
    echo "startup --host_jvm_args=-Xmx${DX_BAZEL_HEAP:?}"
  } > "${rc}.dx"
  mv "${rc}.dx" "${rc}"
done
