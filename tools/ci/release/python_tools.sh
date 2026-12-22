#!/usr/bin/env bash
set -euo pipefail
out="${RUNNER_TEMP:?}/python-tools-out"
rm -rf "${out}"
mkdir -p "${out}"
target=//core/quality/tools/python_bundle:release_assets
bazel build --//config:python_bundles "${target}"
root="$(bazel info execution_root)"
files="$(bazel cquery --//config:python_bundles --output=files "${target}")"
while read -r built; do
  cp "${root}/${built}" "${out}/"
done <<< "${files}"
for asset in "${out}"/*.tar.gz; do
  case "${asset##*/}" in
    *-windows-*) launcher='^\./bin/[a-z_]+\.cmd$' ;;
    *) launcher='^\./bin/[a-z_]+$' ;;
  esac
  entries="$(tar -tzf "${asset}")"
  launchers=0
  while read -r entry; do
    if [[ ${entry} =~ ${launcher} ]]; then
      launchers=$((launchers + 1))
    fi
  done <<< "${entries}"
  if [[ ${launchers} != 1 ]]; then
    echo "${asset} has no single bin/ launcher" >&2
    exit 1
  fi
done
bazel test //tools/testing:python_action_replay_test
bazel="$(command -v bazel)"
bazel run //tools/testing:determinism_check -- relocated --bazel "${bazel}" --out "${RUNNER_TEMP}/determinism" --//config:python_bundles "${target}"
ls -l "${out}"
