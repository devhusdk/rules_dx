#!/usr/bin/env bash
set -euo pipefail
dx=${DX_CHECK_BIN:-dx}
read -ra scope <<< "${SCOPE-}"
read -ra build <<< "--lockfile_mode=error --allow_analysis_cache_discard=false --//config:cross_tests ${BAZEL_CONFIG-} ${BB_ARGS-}"
read -ra select <<< "${TESTS-} --keep_going"
dx_settings=(--@rules_dx//config:clippy_output_diagnostics=true --@rules_dx//config:rustc_output_diagnostics=true)
export DX_LAUNCHER_BAZEL_FLAGS="${build[*]} ${dx_settings[*]}"
export DX_NESTED_BAZEL_FLAGS="${BB_ARGS-}"
if [[ -n ${DX_JOB_STARTED-} && -n ${DX_JOB_TIMEOUT_MINUTES-} ]]; then
  export DX_STOP_AT=$((DX_JOB_STARTED + DX_JOB_TIMEOUT_MINUTES * 60 - 300))
fi
reports=()
if [[ -n ${DX_RESULTS_DIR-} ]]; then
  mkdir -p "${DX_RESULTS_DIR}"
  reports=(--report "results=${DX_RESULTS_DIR}/results.json")
fi
if [[ -z ${DX_SHADOW_REPORT-} || " ${scope[*]-} " != *" --shadow "* ]]; then
  exec "${dx}" check ${scope[@]+"${scope[@]}"} ${reports[@]+"${reports[@]}"} -- "${build[@]}" "${select[@]}" < /dev/null
fi
mkdir -p "$(dirname "${DX_SHADOW_REPORT}")"
code=0
"${dx}" check ${scope[@]+"${scope[@]}"} ${reports[@]+"${reports[@]}"} -- "${build[@]}" "${select[@]}" < /dev/null | tee "${DX_SHADOW_REPORT}" || code=$?
line=$(jq -R -r -s '
  [split("\n")[] | fromjson? | select(type == "object")] as $events
  | ($events | map(select(.event == "command_started")) | first.affected // {}) as $plan
  | ($events | map(select(.event == "command_finished")) | first // {}) as $done
  | ($done.tests // {}) as $tests
  | if $done.results_complete == false then
      "affected shadow: comparison skipped: run results incomplete, selected \($plan.tests // [] | length) tests"
    else
      "affected shadow: selected \($plan.tests // [] | length) of \(($tests.passed // 0) + ($tests.failed // 0) + ($tests.skipped // 0) + ($tests.no_cases // 0)) tests, misses \($done.shadow.missed // [] | length)"
    end
' "${DX_SHADOW_REPORT}" 2> /dev/null || true)
if [[ -n ${line} ]]; then
  echo "${line}"
  echo "${line}" >> "${GITHUB_STEP_SUMMARY:-/dev/null}"
fi
exit "${code}"
