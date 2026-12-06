#!/bin/sh
message=$(sed -n 's/^fail=//p' "$0.launch") || exit 2
printf '%s\n' "${message}" >&2
exit 2
