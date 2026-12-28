#!/usr/bin/env bash

failures=0

expect() {
  if [ "$2" != "$3" ]; then
    echo "FAIL: $1: want '$2', got '$3'" >&2
    failures=$((failures + 1))
  fi
}

finish() {
  [ "${failures}" -eq 0 ]
}

source_file() {
  realpath "${BASH_SOURCE[0]}"
}
