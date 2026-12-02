#!/bin/sh
set -eu

check="$3"

bin="$1"
report="$2"
export TEST_UNDECLARED_OUTPUTS_DIR="$TEST_TMPDIR/outputs"
mkdir -p "$TEST_UNDECLARED_OUTPUTS_DIR"
"$report" "$bin" --bench --output-format bencher >/dev/null

json="$TEST_UNDECLARED_OUTPUTS_DIR/dx-bench.json"
"$check" "$json" "parse_small"
