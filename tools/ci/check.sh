#!/usr/bin/env bash
set -euo pipefail
dx=${DX_CHECK_BIN:-dx}
read -ra scope <<< "${SCOPE-}"
read -ra build <<< "--lockfile_mode=error --allow_analysis_cache_discard=false --//config:cross_tests ${BAZEL_CONFIG-} ${BB_ARGS-}"
read -ra select <<< "${TESTS-} --keep_going"
dx_settings=(--@rules_dx//config:clippy_output_diagnostics=true --@rules_dx//config:rustc_output_diagnostics=true)
export DX_LAUNCHER_BAZEL_FLAGS="${build[*]} ${dx_settings[*]}"
export DX_NESTED_BAZEL_FLAGS="${BB_ARGS-}"
reports=()
if [[ -n ${DX_RESULTS_DIR-} ]]; then
  mkdir -p "${DX_RESULTS_DIR}"
  reports=(--report "results=${DX_RESULTS_DIR}/results.json")
fi
exec "${dx}" check ${scope[@]+"${scope[@]}"} ${reports[@]+"${reports[@]}"} -- "${build[@]}" "${select[@]}" < /dev/null
