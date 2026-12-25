#!/usr/bin/env bash
set -euo pipefail
out="${RUNNER_TEMP:?}/jars-out"
rm -rf "${out}"
mkdir -p "${out}"
release_assets=//cli/prebuilt:release_assets
bazel build "${release_assets}" --noshow_progress
root="$(bazel info execution_root)"
listed="$(bazel cquery --output=files "${release_assets}")"
jars=()
while read -r job _ _ asset label; do
  if [[ ${job} == jars ]]; then
    jars+=("${label} ${asset}")
  fi
done < "${root}/${listed}"
targets=()
for jar in "${jars[@]}"; do
  targets+=("${jar%% *}")
done
bazel build "${targets[@]}"
for jar in "${jars[@]}"; do
  asset="${out}/${jar#* }"
  built="$(bazel cquery --output=files "${jar%% *}")"
  cp "${root}/${built}" "${asset}"
  unzip -l "${asset}" META-INF/MANIFEST.MF > /dev/null || {
    echo "${asset} is not a jar" >&2
    exit 1
  }
done
bazel test //tools/testing:java_action_replay_test //tools/testing:kotlin_action_replay_test //tools/testing:scala_action_replay_test
bazel="$(command -v bazel)"
bazel run //tools/testing:determinism_check -- relocated --bazel "${bazel}" --out "${RUNNER_TEMP}/determinism" "${targets[@]}"
ls -l "${out}"
