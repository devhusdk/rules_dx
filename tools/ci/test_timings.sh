#!/usr/bin/env bash
set -euo pipefail
dir=${1:?usage: test_timings.sh <results-dir> [count]}
count=${2:-25}
shopt -s nullglob
files=("${dir}"/*.json)
echo "## Slowest tests"
if ((${#files[@]} == 0)); then
  echo
  echo "No test results were written."
  exit 0
fi
echo
echo "| Target | Seconds | Shard | Size | Timeout (s) | Cached |"
echo "| --- | ---: | ---: | --- | ---: | --- |"
jq -s -r --argjson count "${count}" '
  [.[].results[]? | select(.duration_millis != null)]
  | sort_by(-.duration_millis)
  | .[:$count][]
  | "| `\(.target)` | \(.duration_millis / 1000) | \(.shard // "-") | \(.size // "-") | \(.timeout_seconds // "-") | \(.cached // false) |"
' "${files[@]}"
