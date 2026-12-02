#!/bin/sh
set -eu

check="$2"

bin="$1"
export TEST_UNDECLARED_OUTPUTS_DIR="$TEST_TMPDIR/outputs"
./go/private/bench_run.sh "$bin" -test.bench=. -test.run='^$' -test.benchmem -test.benchtime=10x -test.count=1 >/dev/null

json="$TEST_UNDECLARED_OUTPUTS_DIR/dx-bench.json"
"$check" "$json" "BenchmarkParse ns/op" "BenchmarkParse B/op" "BenchmarkParse allocs/op"
