#!/usr/bin/env bash
set -euo pipefail
bazel="${BAZEL_BIN:-bazel}"
bin="${RUNNER_TEMP:?}/dx-path"
read -ra options <<< "${BAZEL_CONFIG-} ${BB_ARGS-}"
read -ra extra <<< "${DX_BUILD_DX_FLAGS-}"
read -ra later <<< "${DX_BUILD_DX_TARGETS-}"
flags=(
  --allow_analysis_cache_discard=false
  ${extra[@]+"${extra[@]}"}
  ${options[@]+"${options[@]}"}
  --@rules_dx//config:clippy_output_diagnostics=true
  --@rules_dx//config:rustc_output_diagnostics=true
)
if [[ -n ${DX_PROFILE_DIR-} ]]; then
  mkdir -p "${DX_PROFILE_DIR}"
  flags+=("--profile=${DX_PROFILE_DIR}/setup-dx.json.gz")
fi
targets=(//cli/cli:dx)
if [[ ${DX_PREBUILT_DISTDIR-} == true ]]; then
  targets+=(//tools/prebuilt:release)
fi
"${bazel}" build "${flags[@]}" "${targets[@]}" ${later[@]+"${later[@]}"}
mkdir -p "${bin}"
suffix=""
if [[ ${RUNNER_OS:-} == Windows ]]; then
  suffix=.exe
fi
cp "bazel-bin/cli/cli/dx${suffix}" "${bin}/dx${suffix}"
echo "${bin}" >> "${GITHUB_PATH:?}"
if [[ ${DX_PREBUILT_DISTDIR-} == true ]]; then
  "bazel-bin/tools/prebuilt/release${suffix}" distdir --repo "${GITHUB_REPOSITORY:?}" --dir "${RUNNER_TEMP}/dx-prebuilt-distdir" --rc user.bazelrc
fi
