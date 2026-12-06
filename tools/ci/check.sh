#!/usr/bin/env bash
set -euo pipefail
dx=${DX_CHECK_BIN:-tools/dx}
read -ra scope <<< "${SCOPE-}"
read -ra build <<< "--lockfile_mode=error --allow_analysis_cache_discard=false ${BAZEL_CONFIG-} ${BB_ARGS-}"
read -ra select <<< "${TESTS-} --keep_going"
dx_settings=(--@rules_dx//config:clippy_output_diagnostics=true --@rules_dx//config:rustc_output_diagnostics=true)
export DX_LAUNCHER_BAZEL_FLAGS="${build[*]} ${dx_settings[*]}"
exec "${dx}" check ${scope[@]+"${scope[@]}"} -- "${build[@]}" "${select[@]}" < /dev/null
