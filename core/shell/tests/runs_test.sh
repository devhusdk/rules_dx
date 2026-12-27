#!/usr/bin/env bash
set -euo pipefail

here="$(dirname "$0")"
# shellcheck source=core/shell/tests/lib/expect.sh
source "${here}/lib/expect.sh"

expect "the arguments of the target" "first|two words" "$1|$2"
expect "the environment of the target" "from env" "${GREETING:?}"

greeting="$(tr -d '\r' <"${here}/greeting.txt")"
expect "a file in data" "hello from data" "${greeting}"

show_args="$3"
shown="$("${show_args}" "a b" "")"
expect "the arguments of a shell_binary" "[a b][]" "${shown}"

code=0
"${show_args}" --exit 7 || code=$?
expect "the exit code of a shell_binary" 7 "${code}"

scratch="$(mktemp -d)"
trap 'rm -rf "${scratch}"' EXIT
printf 'b\na\n' >"${scratch}/lines"
sorted="$(sort "${scratch}/lines")"
expect "the programs beside the shell" $'a\nb' "${sorted}"

finish
