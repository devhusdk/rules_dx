#!/usr/bin/env bash
set -euo pipefail
host="${PLATFORM:?}"
host="${host/_/-}"
out="${RUNNER_TEMP:?}/haskell-out"
rm -rf "${out}"
mkdir -p "${out}"
target=//haskell/private/coverage:hpc_lcov_source
asset="${out}/dx-hpc-lcov-${host}"
bazel="$(command -v bazel)"
suffix=
flags=()
case "${host}" in
  linux-x86_64) flags=(--platforms=//tools/platforms:linux_x86_64_musl --features=fully_static_link) ;;
  linux-arm64) flags=(--platforms=//tools/platforms:linux_arm64_musl --features=fully_static_link) ;;
  windows-*)
    flags=(--//haskell/private/toolchain:ghc_mingw=True)
    bazel="$(cygpath -w "${bazel}")"
    suffix=.exe
    ;;
  *) ;;
esac
bazel build ${flags[@]+"${flags[@]}"} "${target}"
root="$(bazel info ${flags[@]+"${flags[@]}"} execution_root)"
built="$(bazel cquery ${flags[@]+"${flags[@]}"} --output=files "${target}" | sed -n '/\.sh$/!{p;q;}')"
cp "${root}/${built}" "${asset}"
chmod +x "${asset}"
case "${host}" in
  linux-*)
    segments="$(readelf -l "${asset}")"
    if [[ ${segments} == *INTERP* ]]; then
      echo "${asset##*/} is dynamically linked" >&2
      exit 1
    fi
    sections="$(readelf -S "${asset}")"
    if [[ ${sections} == *.note.ABI-tag* ]]; then
      echo "${asset##*/} links glibc instead of musl" >&2
      exit 1
    fi
    ;;
  macos-*)
    libraries="$(otool -L "${asset}")"
    if [[ ${libraries} == *libHS* ]]; then
      echo "${asset##*/} links a libHS dylib" >&2
      exit 1
    fi
    codesign --verify "${asset}" 2> /dev/null || codesign --force -s - "${asset}"
    ;;
  *) ;;
esac
bazel test ${flags[@]+"${flags[@]}"} //tools/testing:haskell_action_replay_test
bazel run //tools/testing:determinism_check -- relocated --bazel "${bazel}" --out "${RUNNER_TEMP}/determinism" ${flags[@]+"${flags[@]}"} "${target}"
cp "${asset}" "${RUNNER_TEMP}/hpc-lcov-check${suffix}"
"${RUNNER_TEMP}/hpc-lcov-check${suffix}" +RTS --info -RTS
ls -l "${out}"
