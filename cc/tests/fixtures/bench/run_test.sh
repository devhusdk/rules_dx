#!/bin/sh
set -eu

check="$2"

bin="$1"
export TEST_UNDECLARED_OUTPUTS_DIR="$TEST_TMPDIR/outputs"
./cc/private/bench_run.sh "$bin" --benchmark_min_time=10x >/dev/null

json="$TEST_UNDECLARED_OUTPUTS_DIR/dx-bench.json"
"$check" "$json" "BM_Parse ns"
