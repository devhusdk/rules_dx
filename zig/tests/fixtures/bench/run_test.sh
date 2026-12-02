#!/bin/sh
set -eu

check="$3"

runner="$1"
bin="$2"
export TEST_UNDECLARED_OUTPUTS_DIR="$TEST_TMPDIR/outputs"
"$runner" "$bin" >/dev/null

json="$TEST_UNDECLARED_OUTPUTS_DIR/dx-bench.json"
"$check" "$json" "parse ns/op"
