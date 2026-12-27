#!/usr/bin/env bash
set -euo pipefail
branch="${1:?}"
from="${2:?}"
to="${3:?}"
changes="${RUNNER_TEMP:?}/update-changes"
mapfile -t set_files <"${0%/*}/update_set_files.txt"

refuse() {
  echo "$1"
  exit "${2:-1}"
}

check_path() {
  case "$1" in
  .github/* | tools/ci/*)
    if [[ ${branch} == dx-update/* ]]; then
      refuse "it changes ${1@Q}, a file under .github/ or tools/ci/." 3
    fi
    ;;
  MODULE.bazel.lock | */MODULE.bazel.lock) return ;;
  *) ;;
  esac
  if [[ ${branch} == dx-update/* ]]; then
    case "$1" in
    MODULE.bazel | .bazelversion | core/modules/bcr_newest.json | \
      pins.json | */pins.json | core/quality/artifacts/tools.lock.json | \
      core/pins_data.bzl | core/quality_pins_data.bzl | core/pins/*.bzl | \
      gazelle/erlang/otp_modules.txt | \
      gazelle/haskell/boot_modules.txt | \
      gazelle/ocaml/stdlib_modules.txt | \
      patches/*.patch | \
      python/tests/stdlib_bytecode_*.sha256) return ;;
    *) ;;
    esac
    for name in "${set_files[@]}"; do
      file="${1##*/}"
      if [[ ${name} == /* ]]; then file="/$1"; fi
      if [[ ${file} == "${name}" ]]; then return; fi
      start="${name%%\**}"
      if [[ ${name} == *\** && ${file} == "${start}"*"${name#*\*}" && ${file#"${start}"} != */* ]]; then
        return
      fi
    done
  fi
  refuse "${1@Q} is not a file that this update may change."
}

git diff-tree -r -z --no-renames "${from}" "${to}" >"${changes}"
while IFS=' ' read -r -d '' _ mode _ && IFS= read -r -d '' path; do
  if [[ ${mode} != 100644 && ${mode} != 000000 ]]; then
    refuse "it gives ${path@Q} the mode ${mode}."
  fi
  check_path "${path}"
done <"${changes}"
