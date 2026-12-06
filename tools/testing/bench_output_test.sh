#!/bin/sh
set -eu
: "${TEST_TMPDIR:?}"

usage() {
    echo "usage: bench_output_test.sh CHECK NAME... -- COMMAND [ARG...]" >&2
    exit 2
}

[ "$#" -ge 3 ] || usage
check="$1"
shift

names=""
while [ "$#" -gt 0 ] && [ "$1" != "--" ]; do
    names="${names}
$1"
    shift
done
[ "${1:-}" = "--" ] || usage
shift
[ "$#" -gt 0 ] || usage

export TEST_UNDECLARED_OUTPUTS_DIR="${TEST_TMPDIR}/outputs"
mkdir -p "${TEST_UNDECLARED_OUTPUTS_DIR}"
"$@" >/dev/null

json="${TEST_UNDECLARED_OUTPUTS_DIR}/dx-bench.json"
oldifs="${IFS}"
IFS='
'
set -f
# shellcheck disable=SC2086
set -- ${names}
IFS="${oldifs}"
exec "${check}" "${json}" "$@"
