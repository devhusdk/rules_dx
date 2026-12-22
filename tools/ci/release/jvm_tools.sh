#!/usr/bin/env bash
set -euo pipefail
out="${RUNNER_TEMP:?}/jars-out"
rm -rf "${out}"
mkdir -p "${out}"
jars=(
  "//avro/private/tools/avro_union:avro_union_deploy.jar dx-avro-union-any.jar"
  "//java/private/quality/tools/javac_check:javac_check_deploy.jar dx-javac-check-any.jar"
  "//tools/docs/jvm/javadoc:javadoc_extract_deploy.jar dx-javadoc-extract-any.jar"
  "//java/private/jmh:jmh_generate_deploy.jar dx-jmh-generate-any.jar"
  "//java/private/quality/tools/jvm_host:jvm_host_deploy.jar dx-jvm-host-any.jar"
  "//java/private/quality/tools/kotlinc_check:kotlinc_check_deploy.jar dx-kotlinc-check-any.jar"
  "//java/private/quality/tools/scalac_check:scalac_check_deploy.jar dx-scalac-check-any.jar"
  "//tools/docs/jvm/dokka:dokka_extract_deploy.jar dx-dokka-extract-any.jar"
  "//tools/docs/jvm/scaladoc:scaladoc_extract_deploy.jar dx-scaladoc-extract-any.jar"
)
targets=()
for jar in "${jars[@]}"; do
  targets+=("${jar%% *}")
done
bazel build "${targets[@]}"
root="$(bazel info execution_root)"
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
