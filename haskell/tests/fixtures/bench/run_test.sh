#!/bin/sh
set -eu

check="$2"

bin="$1"
export TEST_UNDECLARED_OUTPUTS_DIR="$TEST_TMPDIR/outputs"
./haskell/private/bench_run.sh "$bin" --stdev 100 >/dev/null

json="$TEST_UNDECLARED_OUTPUTS_DIR/dx-bench.json"
"$check" "$json" "All.sum ns/op"
