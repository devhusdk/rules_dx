#!/bin/sh
set -eu
printed="$("${PROGRAM:?}")"
[ "${printed}" = covered ]
