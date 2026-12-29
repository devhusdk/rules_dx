#!/usr/bin/env bash
set -euo pipefail
dx=${DX_CHECK_BIN:-dx}
read -ra scope <<<"${SCOPE-}"
verb=${DX_VERB:-check}
keep=
if [[ ${verb} == check ]]; then
  keep=--allow_analysis_cache_discard=false
fi
read -ra build <<<"--lockfile_mode=error ${keep} --//config:cross_tests ${BAZEL_CONFIG-} ${BB_ARGS-}"
select=(--test_tag_filters= --keep_going)
if [[ -n ${DX_JOB_STARTED-} && -n ${DX_JOB_TIMEOUT_MINUTES-} ]]; then
  export DX_STOP_AT=$((DX_JOB_STARTED + DX_JOB_TIMEOUT_MINUTES * 60 - 300))
fi
reports=()
if [[ -n ${DX_RESULTS_DIR-} ]]; then
  mkdir -p "${DX_RESULTS_DIR}"
  reports=(--report "results=${DX_RESULTS_DIR}/results.json")
  if [[ " ${scope[*]-} " == *" --coverage "* ]]; then
    mkdir -p "${DX_RESULTS_DIR}/coverage"
    reports+=(--report "sources=${DX_RESULTS_DIR}/coverage/sources.json")
  fi
fi
if [[ ${verb} == test ]]; then
  exec "${dx}" test ${scope[@]+"${scope[@]}"} ${reports[@]+"${reports[@]}"} -- "${build[@]}" "${select[@]}" </dev/null
fi
exec "${dx}" check ${scope[@]+"${scope[@]}"} ${reports[@]+"${reports[@]}"} -- "${build[@]}" "${select[@]}" </dev/null
