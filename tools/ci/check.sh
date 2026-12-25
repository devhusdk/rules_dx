#!/usr/bin/env bash
set -uo pipefail
dx=${DX_CHECK_BIN:-dx}
read -ra scope <<< "${SCOPE-}"
read -ra build <<< "--lockfile_mode=error --allow_analysis_cache_discard=false --//config:cross_tests ${BAZEL_CONFIG-} ${BB_ARGS-}"
DX_STOP_AT=$(($(date +%s) + 44 * 60))
export DX_STOP_AT
status=0
for phase in format typecheck lint; do
  echo "PHASE ${phase} start $(date -u +%T)"
  "${dx}" "${phase}" --max-findings 0 "${scope[@]}" -- "${build[@]}" --keep_going < /dev/null
  code=$?
  echo "PHASE ${phase} exit ${code} $(date -u +%T)"
  [[ ${code} == 0 ]] || status=1
done
exit "${status}"
