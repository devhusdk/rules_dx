#!/usr/bin/env bash
set -uo pipefail

derived_data="$1"
outputs="$2"
shift 2

# Why: test outputs are public, and xcodebuild can log the environment of the app it starts. Only the time, the process and the plain words at the start of a message are kept, because a value in an environment dump follows "=", ":" or a quote.
keep_logs() {
  local stamp='([0-9]{4}-[0-9]{2}-[0-9]{2} )?[0-9]{2}:[0-9]{2}:[0-9]{2}([.][0-9]+)?( [+-][0-9]{4})?'
  local log
  find "${derived_data}" -type f -name '*.log' | while IFS= read -r log; do
    echo "== ${log##*/}"
    LC_ALL=C sed -nE "s/^(${stamp})( [A-Za-z]+\[[0-9:]+\])( \[MT\])?(( [A-Za-z]+[,.]?)*)([: ].*)?$/\1\5\7/p" "${log}"
  done >"${outputs}/xcodebuild_logs.txt"
}

stopped=false
trap 'stopped=true' TERM
"$@" 8>&- &
wait "$!"
status=$?

# Why: the test's own output pipe ends with the same signal, so the report goes to descriptor 8, the log of the runner. Bazel may kill this script at any time, so the cheapest facts come first.
if [[ ${stopped} == true ]]; then
  {
    echo "xcodebuild was stopped after ${SECONDS}s"
    uptime
    echo "CPU % | memory KB | CPU time | state | process"
    ps -A -o pcpu= -o rss= -o time= -o state= -o ucomm= | sort -rn | head -n 25
  } >&8
  keep_logs
  wait
  {
    echo "CPU time of this script, then of xcodebuild (user, system):"
    times
  } >&8
  exit 143
fi
[[ ${status} -eq 0 ]] || keep_logs
exit "${status}"
