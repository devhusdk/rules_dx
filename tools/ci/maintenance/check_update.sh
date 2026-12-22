#!/usr/bin/env bash
set -euo pipefail
branch="${1:?}"
folder="${UPDATES:?}/${branch}"
changes="${RUNNER_TEMP:?}/update-changes"
export GIT_INDEX_FILE="${RUNNER_TEMP}/update-index"
export GIT_AUTHOR_NAME="github-actions[bot]" GIT_AUTHOR_EMAIL="41898282+github-actions[bot]@users.noreply.github.com"
export GIT_COMMITTER_NAME="${GIT_AUTHOR_NAME}" GIT_COMMITTER_EMAIL="${GIT_AUTHOR_EMAIL}"

refuse() {
  echo "::error title=Update refused::${branch@Q} is not published: $1"
  exit 1
}

check_path() {
  case "$1" in
    .github/* | tools/ci/*)
      if [[ ${branch} == dx-update/* ]]; then
        echo "::warning title=Update needs a person::${branch} changes ${1@Q}. CI publishes no change under .github/ or tools/ci/, so open its pull request with: dx update --pr --allow-major ${branch#dx-update/}"
        exit 3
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
        patches/*.patch | patches/README.md | patches/overrides.bzl) return ;;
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

if [[ ! ${branch} =~ ^(dx-update/[A-Za-z0-9._-]+|locks/refresh)$ ]] || ! git check-ref-format "refs/heads/${branch}"; then
  refuse "it is not the branch of an update."
fi
if jq -e '.close | strings' "${folder}/update.json" > /dev/null; then
  exit 0
fi
if ! title="$(jq -er '.title | strings | split("\n")[0]' "${folder}/update.json")"; then
  refuse "its update.json has no title."
fi
git read-tree HEAD
if ! answer="$(git apply --cached --whitespace=nowarn "${folder}/changes.patch" 2>&1)"; then
  refuse "its patch does not apply: ${answer@Q}"
fi
tree="$(git write-tree)"
git diff-tree -r -z --no-renames HEAD "${tree}" > "${changes}"
while IFS=' ' read -r -d '' _ mode _ && IFS= read -r -d '' path; do
  if [[ ${mode} != 100644 && ${mode} != 000000 ]]; then
    refuse "it gives ${path@Q} the mode ${mode}."
  fi
  check_path "${path}"
done < "${changes}"
commit="$(git commit-tree "${tree}" -p HEAD -m "${title}")"
git update-ref "refs/updates/${branch}" "${commit}"
