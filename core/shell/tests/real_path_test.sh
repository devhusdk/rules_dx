#!/usr/bin/env bash
set -euo pipefail

script="$(realpath "$0")"
real="$(dirname "${script}")"
# shellcheck source=core/shell/tests/lib/expect.sh
source "${real}/lib/expect.sh"

greeting="$(cat "${real}/greeting.txt")"
expect "a file in data" "hello from data" "${greeting}"
found=no
[[ ! -e "${real}/lazy_tests.bzl" ]] || found=yes
expect "a file that is not in data" no "${found}"

sourced="$(source_file)"
found=no
[[ ! -e "${sourced%/*}/../lazy_tests.bzl" ]] || found=yes
expect "a file that is not in data, from a sourced script" no "${found}"

folder="$(pwd -P)"
runfiles="$(cd "${TEST_SRCDIR:?}/${TEST_WORKSPACE:?}" && pwd -P)"
expect "the working folder" "${runfiles}" "${folder}"
files="$(ls -A "${TEST_TMPDIR:?}")"
expect "the folder for temporary files" "" "${files}"

finish
