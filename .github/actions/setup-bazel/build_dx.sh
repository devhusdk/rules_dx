#!/usr/bin/env bash
set -euo pipefail
bazel="${BAZEL_BIN:-bazel}"
bin="${RUNNER_TEMP:?}/dx-path"
read -ra options <<< "${BAZEL_CONFIG-} ${BB_ARGS-}"
# The job's later Bazel commands pass --allow_analysis_cache_discard=false, so
# any build option they add must reach this build too (DX_BUILD_DX_FLAGS).
read -ra extra <<< "${DX_BUILD_DX_FLAGS-}"
flags=(
  --allow_analysis_cache_discard=false
  ${extra[@]+"${extra[@]}"}
  ${options[@]+"${options[@]}"}
  --@rules_dx//config:clippy_output_diagnostics=true
  --@rules_dx//config:rustc_output_diagnostics=true
)
"${bazel}" build "${flags[@]}" //cli/cli:dx
mkdir -p "${bin}"
suffix=""
if [[ ${RUNNER_OS:-} == Windows ]]; then
  suffix=.exe
fi
output_dir="$("${bazel}" info "${flags[@]}" bazel-bin)"
cp "${output_dir}/cli/cli/dx${suffix}" "${bin}/dx${suffix}"
echo "${bin}" >> "${GITHUB_PATH:?}"
