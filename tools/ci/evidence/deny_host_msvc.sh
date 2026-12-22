#!/usr/bin/env bash
set -eo pipefail
read -ra flags <<< "${DX_FLAGS:?}"
program_files="${PROGRAMFILES:-$(printenv ProgramFiles || true)}"
program_files_x86="$(printenv 'ProgramFiles(x86)' || true)"
denies=()
for root in "${program_files}" "${program_files_x86}"; do
  if [[ -z ${root} ]]; then
    continue
  fi
  for name in "Microsoft Visual Studio" "Windows Kits" "Microsoft SDKs"; do
    dir="${root}\\${name}"
    path="$(cygpath -u "${dir}")"
    if [[ -d ${path} ]]; then
      denies+=(--deny "${dir}")
    fi
  done
done
bazel run --noshow_progress "${flags[@]}" //tools/testing/hermetic:appcontainer_run -- \
  --backend user --ensure-host-denies "${denies[@]}"
