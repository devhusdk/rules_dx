#!/usr/bin/env bash
set -euo pipefail
branch="${1:?}"
from="${2:?}"
to="${3:?}"
changes="${RUNNER_TEMP:?}/update-changes"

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
        pins.json | */pins.json | core/quality/artifacts/lock.json | \
        core/pins_data.bzl | core/quality_pins_data.bzl | core/pins/*.bzl | \
        gazelle/erlang/otp_modules.txt | \
        gazelle/ocaml/stdlib_modules.txt | \
        patches/*.patch | \
        python/tests/stdlib_bytecode_*.sha256) return ;;
      *) ;;
    esac
    case "${1##*/}" in
      *.lock.json | *maven_install.json | Manifest.bazel.json | dub.selections.json | \
        Cargo.lock | Gemfile.lock | composer.lock | mix.lock | rebar.lock | paket.lock | pubspec.lock | uv.lock | \
        go.sum | pnpm-lock.yaml | stack.yaml.lock | cabal.project.freeze | cpanfile.snapshot | \
        Manifest.toml | Package.resolved | .terraform.lock.hcl | *.opam.locked) return ;;
      Cargo.toml | Project.toml | pyproject.toml | fpm.toml | libs.versions.toml | \
        package.json | pnpm-workspace.yaml | composer.json | dub.json | dub.sdl | bicepconfig.json | \
        go.mod | Gemfile | paket.dependencies | pubspec.yaml | requirements.yml | cpanfile | cabal.project | \
        mix.exs | rebar.config | build.zig.zon | Package.swift | *.opam | *.rockspec) return ;;
      *) ;;
    esac
  fi
  refuse "${1@Q} is not a file that this update may change."
}

git diff-tree -r -z --no-renames "${from}" "${to}" > "${changes}"
while IFS=' ' read -r -d '' _ mode _ && IFS= read -r -d '' path; do
  if [[ ${mode} != 100644 && ${mode} != 000000 ]]; then
    refuse "it gives ${path@Q} the mode ${mode}."
  fi
  check_path "${path}"
done < "${changes}"
