#!/bin/sh
# shellcheck source=/dev/null
. ./setup.sh
"$(dirname "$0")/greet.sh" | grep -q hello
