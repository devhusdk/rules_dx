#!/usr/bin/env bash
set -euo pipefail
dx=${DX_CHECK_BIN:-dx}
read -ra scope <<< "${SCOPE-}"
read -ra build <<< "--lockfile_mode=error --allow_analysis_cache_discard=false --//config:cross_tests ${BAZEL_CONFIG-} ${BB_ARGS-}"
if [[ ${1-} == analyse ]]; then
  exec "${BAZEL_BIN:-bazel}" build --nobuild --keep_going "${build[@]}" --@rules_dx//config:clippy_output_diagnostics=true --@rules_dx//config:rustc_output_diagnostics=true //...
fi
select=(--test_tag_filters= --keep_going)
if [[ -n ${DX_JOB_STARTED-} && -n ${DX_JOB_TIMEOUT_MINUTES-} ]]; then
  export DX_STOP_AT=$((DX_JOB_STARTED + DX_JOB_TIMEOUT_MINUTES * 60 - 300))
fi
reports=()
if [[ -n ${DX_RESULTS_DIR-} ]]; then
  mkdir -p "${DX_RESULTS_DIR}"
  reports=(--report "results=${DX_RESULTS_DIR}/results.json")
fi
exec "${dx}" check ${scope[@]+"${scope[@]}"} ${reports[@]+"${reports[@]}"} -- "${build[@]}" "${select[@]}" < /dev/null
