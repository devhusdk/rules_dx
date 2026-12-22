#!/usr/bin/env bash
set -euo pipefail
out="${RUNNER_TEMP:?}/go-out"
rm -rf "${out}"
mkdir -p "${out}"
package=//go/private/tools/analysis/dx_go
hosts=(linux-x86_64 linux-arm64 macos-arm64 macos-x86_64 windows-x86_64 windows-arm64)
targets=()
for host in "${hosts[@]}"; do
  targets+=("${package}:dx_go_${host//-/_}")
done
bazel build "${targets[@]}"
root="$(bazel info execution_root)"
for host in "${hosts[@]}"; do
  built="$(bazel cquery --output=files "${package}:dx_go_${host//-/_}")"
  asset="${out}/dx-go-${host}"
  cp "${root}/${built}" "${asset}"
  chmod 0755 "${asset}"
  case "${host}" in
    linux-x86_64) wanted=("ELF 64-bit" "x86-64" "statically linked") ;;
    linux-arm64) wanted=("ELF 64-bit" "aarch64" "statically linked") ;;
    macos-arm64) wanted=("Mach-O 64-bit" "arm64") ;;
    macos-x86_64) wanted=("Mach-O 64-bit" "x86_64") ;;
    windows-x86_64) wanted=("PE32[+]" "x86-64") ;;
    windows-arm64) wanted=("PE32[+]" "Aarch64|ARM64") ;;
    *)
      echo "no file format is known for ${host}" >&2
      exit 1
      ;;
  esac
  kind="$(file -b "${asset}")"
  for token in "${wanted[@]}"; do
    if [[ ! ${kind} =~ ${token} ]]; then
      echo "${asset} is not ${token}: ${kind}" >&2
      exit 1
    fi
  done
done
check="${RUNNER_TEMP}/go-check"
rm -rf "${check}"
mkdir -p "${check}"
cp "${out}/dx-go-linux-x86_64" "${check}/dx_modfmt"
(cd "${check}" && ./dx_modfmt -c)
rm -rf "${check}"
bazel test //tools/testing:go_action_replay_test
bazel="$(command -v bazel)"
bazel run //tools/testing:determinism_check -- relocated --bazel "${bazel}" --out "${RUNNER_TEMP}/determinism" "${targets[@]}"
ls -l "${out}"
