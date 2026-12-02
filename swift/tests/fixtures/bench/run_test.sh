#!/bin/sh
set -eu

check="$2"

export TEST_UNDECLARED_OUTPUTS_DIR="$TEST_TMPDIR/outputs"
"$1" >/dev/null

json="$TEST_UNDECLARED_OUTPUTS_DIR/dx-bench.json"
"$check" "$json" "parse_small"
