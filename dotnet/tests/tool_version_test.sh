#!/usr/bin/env bash
set -euo pipefail
tool="$1"
want="$2"
got="$("${tool}" --version)"
case "${got}" in
  *"${want}"*) ;;
  *)
    echo "expected version ${want}, got: ${got}" >&2
    exit 1
    ;;
esac
