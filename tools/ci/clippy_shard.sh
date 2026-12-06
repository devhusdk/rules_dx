#!/usr/bin/env bash
set -euo pipefail
bazel=${BAZEL_BIN:-bazel}
dx=${DX_BIN:-dx}
index=$1
count=$2
work=${RUNNER_TEMP:?}
read -ra options <<< "${BAZEL_CONFIG-} ${BB_ARGS-}"
events=()
if [[ -f ${work}/affected.jsonl ]]; then
  events=("${work}/affected.jsonl")
fi
"${bazel}" run "${options[@]}" //tools/ci/e2e_scope:lint_scope_bin -- ${events[@]+"${events[@]}"} > "${work}/lint_query.txt"
: > "${work}/lint_all.txt"
if [[ -s ${work}/lint_query.txt ]]; then
  "${bazel}" query --keep_going --output=label --query_file="${work}/lint_query.txt" > "${work}/lint_all.txt" || (($? == 3))
fi
"${bazel}" run "${options[@]}" //tools/ci/e2e_scope:lint_shard_bin -- "${index}" "${count}" < "${work}/lint_all.txt" > "${work}/lint_tests.txt"
mapfile -t targets < "${work}/lint_tests.txt"
echo "shard ${index} of ${count}: ${#targets[@]} lint tests"
if ((${#targets[@]} == 0)); then
  exit 0
fi
export DX_LAUNCHER_BAZEL_FLAGS="${BAZEL_CONFIG-} ${BB_ARGS-}"
exec "${dx}" test "${targets[@]}" -- "${options[@]}" --config=clippy_lint --config=clippy_all_hosts --keep_going < /dev/null
