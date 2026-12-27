#!/bin/sh
here="$(dirname "$0")"
# shellcheck source=core/quality/testdata/file_libraries/sourced.sh
. "${here}/sourced.sh"
greet
