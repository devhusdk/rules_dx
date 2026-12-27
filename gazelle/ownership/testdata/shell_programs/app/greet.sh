#!/usr/bin/env bash
here="$(cd "$(dirname "$0")" && pwd)"
# shellcheck source=/dev/null
source "${here}/lib/names.sh"
echo "hello ${name:?}"
