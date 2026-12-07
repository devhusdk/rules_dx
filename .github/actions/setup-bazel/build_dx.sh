#!/usr/bin/env bash
set -euo pipefail
bazel="${BAZEL_BIN:-bazel}"
bin="${RUNNER_TEMP:?}/dx-path"
read -ra options <<< "${BAZEL_CONFIG-} ${BB_ARGS-}"
flags=(
  --allow_analysis_cache_discard=false
  ${options[@]+"${options[@]}"}
  --@rules_dx//config:clippy_output_diagnostics=true
  --@rules_dx//config:rustc_output_diagnostics=true
)
"${bazel}" build "${flags[@]}" --remote_download_toplevel //cli/cli:dx
mkdir -p "${bin}"
suffix=""
if [[ ${RUNNER_OS:-} == Windows ]]; then
  suffix=.exe
fi
output_dir="$("${bazel}" info "${flags[@]}" bazel-bin)"
cp "${output_dir}/cli/cli/dx${suffix}" "${bin}/dx${suffix}"
echo "${bin}" >> "${GITHUB_PATH:?}"
