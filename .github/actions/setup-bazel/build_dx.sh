#!/usr/bin/env bash
set -euo pipefail
bazel="${BAZEL_BIN:-bazel}"
bin="${RUNNER_TEMP:?}/dx-path"
read -ra options <<< "${BAZEL_CONFIG-} ${BB_ARGS-}"
read -ra extra <<< "${DX_BUILD_DX_FLAGS-}"
flags=(
  --allow_analysis_cache_discard=false
  ${extra[@]+"${extra[@]}"}
  ${options[@]+"${options[@]}"}
  --@rules_dx//config:clippy_output_diagnostics=true
  --@rules_dx//config:rustc_output_diagnostics=true
)
targets=(//cli/cli:dx)
if [[ ${DX_PREBUILT_DISTDIR-} == true ]]; then
  targets+=(//tools/prebuilt:release)
fi
"${bazel}" build "${flags[@]}" "${targets[@]}"
mkdir -p "${bin}"
suffix=""
if [[ ${RUNNER_OS:-} == Windows ]]; then
  suffix=.exe
fi
output_dir="$("${bazel}" info "${flags[@]}" bazel-bin)"
cp "${output_dir}/cli/cli/dx${suffix}" "${bin}/dx${suffix}"
echo "${bin}" >> "${GITHUB_PATH:?}"
if [[ ${DX_PREBUILT_DISTDIR-} == true ]]; then
  "${output_dir}/tools/prebuilt/release${suffix}" distdir --repo "${GITHUB_REPOSITORY:?}" --dir "${RUNNER_TEMP}/dx-prebuilt-distdir" --rc user.bazelrc
fi
