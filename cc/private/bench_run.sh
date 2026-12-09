#!/bin/sh
set -eu

bench_bin="$1"
shift

out="${TEST_UNDECLARED_OUTPUTS_DIR:?TEST_UNDECLARED_OUTPUTS_DIR is not set}"
log="${TEST_TMPDIR:-${TMPDIR:-/tmp}}/bench.csv"

status=0
"${bench_bin}" --benchmark_format=csv "$@" >"${log}" || status=$?
cat "${log}"
[ "${status}" = 0 ] || exit "${status}"

mkdir -p "${out}"
awk '
function quoted(text,    out, i, ch) {
    out = ""
    for (i = 1; i <= length(text); i++) {
        ch = substr(text, i, 1)
        if (ch == "\\" || ch == "\"") {
            out = out "\\"
        }
        out = out ch
    }
    return out
}
BEGIN { printf "{\"schema\":\"dx-bench/v1\",\"results\":[" }
match($0, /^"([^"]|"")*",/) {
    name = substr($0, 2, RLENGTH - 3)
    gsub(/""/, "\"", name)
    split(substr($0, RLENGTH + 1), field, ",")
    if (field[1] ~ /^[0-9]+$/ && field[4] ~ /^[a-z]+$/) {
        printf "%s{\"name\":\"%s %s\",\"unit\":\"%s\",\"mean\":%s,\"stddev\":0,\"iterations\":%s}", (count++ ? "," : ""), quoted(name), field[4], field[4], field[2], field[1]
    }
}
END { printf "]}\n"; exit count ? 0 : 3 }
' "${log}" >"${out}/dx-bench.json" || {
	echo "bench_run: no benchmark results in the output" >&2
	exit 1
}
