#!/usr/bin/env bash
set -euo pipefail
level="${1:?usage: report.sh error|warning}"
case "${level}" in
  error | warning) ;;
  *)
    echo "report.sh: the level is error or warning, not ${level}" >&2
    exit 2
    ;;
esac
state="${RUNNER_TEMP:?}/dx-free-disk"
[[ -f "${state}/pid" ]] || exit 0
pid="$(cat "${state}/pid")"
echo "disk at the end of the main step"
df -h /
if [[ "${level}" == error ]]; then
  while kill -0 "${pid}" 2>/dev/null; do sleep 1; done
elif kill -0 "${pid}" 2>/dev/null; then
  cat "${state}/log"
  echo "::warning::the background disk cleanup is still running"
  exit 0
fi
cat "${state}/log"
status="$(cat "${state}/status" 2>/dev/null || echo "no status")"
[[ "${status}" != 0 ]] || exit 0
echo "::${level}::the background disk cleanup ended with ${status}"
if [[ "${level}" == error ]]; then
  exit 1
fi
