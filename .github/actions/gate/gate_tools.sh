#!/usr/bin/env bash
set -euo pipefail

release="${GATE_TOOLS_RELEASE:-gate-tools}"
base_url="${GATE_TOOLS_BASE_URL:-https://github.com/${GITHUB_REPOSITORY:-}/releases/download/$release}"
bin="${GATE_TOOLS_BIN:-${RUNNER_TEMP:-/tmp}/dx-bin}"
keep="${GATE_TOOLS_KEEP:-20}"
tools=(@rules_dx//tools/ci/gate_base:gate_base_bin @rules_dx//dx/launch:dx @rules_dx//tools/ci/producers:producers_bin)
files=(gate_base_bin dx producers_bin)

platform_tag() {
  [ "${RUNNER_OS:-}" = Linux ] && [ "${RUNNER_ARCH:-}" = X64 ] || return 1
  printf 'linux-x64-%s\n' "${ImageOS:-unknown}"
}

bazel_flags() {
  read -ra flags <<<"--lockfile_mode=error ${BAZEL_CONFIG:-} ${BB_ARGS:-}"
}

list_dir() {
  if [ -z "$1" ]; then
    git ls-tree HEAD | awk -F'\t' '$1 ~ / blob / && $2 !~ /\.md$/'
  else
    git ls-tree -r HEAD -- "$1/" | awk -F'\t' '$1 ~ / blob /'
  fi
}

tree_key() {
  {
    cat "$1"
    while IFS= read -r dir; do
      printf '== %s\n' "$dir"
      list_dir "$dir"
    done <"$1"
  } | sha256sum | cut -d' ' -f1
}

fetch() {
  local tag work key
  tag="$(platform_tag)" || {
    echo "gate-tools: no prebuilt tools for this host" >&2
    return 1
  }
  work="$(mktemp -d)"
  if ! curl --fail --silent --show-error --location --retry 2 -o "$work/dirs" "$base_url/gate-tools-$tag-dirs.txt"; then
    echo "gate-tools: no published tools yet" >&2
    rm -rf "$work"
    return 1
  fi
  key="$(tree_key "$work/dirs")"
  if ! curl --fail --silent --show-error --location --retry 2 -o "$work/tools.tar" "$base_url/gate-tools-$tag-$key.tar"; then
    echo "gate-tools: no prebuilt tools for inputs $key" >&2
    rm -rf "$work"
    return 1
  fi
  if ! curl --fail --silent --show-error --location --retry 2 -o "$work/tools.sha256" "$base_url/gate-tools-$tag-$key.tar.sha256"; then
    echo "gate-tools: no checksum for inputs $key" >&2
    rm -rf "$work"
    return 1
  fi
  if ! echo "$(cut -d' ' -f1 "$work/tools.sha256")  $work/tools.tar" | sha256sum --check --status; then
    echo "gate-tools: the prebuilt archive for $key fails its checksum" >&2
    rm -rf "$work"
    return 1
  fi
  mkdir -p "$bin"
  tar -xf "$work/tools.tar" -C "$bin" || {
    rm -rf "$work"
    return 1
  }
  rm -rf "$work"
  for file in "${files[@]}"; do
    [ -x "$bin/$file" ] || {
      echo "gate-tools: the prebuilt archive for $key lacks $file" >&2
      return 1
    }
  done
  echo "gate-tools: using the prebuilt tools for inputs $key"
}

build() {
  local flags bin_dir shown built file
  bazel_flags
  shown="$(bazel build "${flags[@]}" --show_result=100 "${tools[@]}" 2>&1 | tee /dev/stderr)"
  bin_dir="$(bazel info "${flags[@]}" bazel-bin)"
  mkdir -p "$bin"
  sed -n 's/^  bazel-bin\///p' <<<"$shown" | grep -E '(^|/)(gate_base_bin|dx|producers_bin)(\.exe)?$' | while read -r built; do
    cp -L "$bin_dir/$built" "$bin/${built##*/}"
  done
  for file in "${files[@]}"; do
    [ -f "$bin/$file" ] || [ -f "$bin/$file.exe" ] || {
      echo "gate-tools: the build did not report $file" >&2
      return 1
    }
  done
}

prune() {
  gh release view "$release" --json assets --jq "[.assets[] | select(.name | endswith(\".tar\"))] | sort_by(.createdAt) | reverse | .[$keep:] | .[].name" |
    while read -r name; do
      gh release delete-asset "$release" "$name" --yes
      gh release delete-asset "$release" "$name.sha256" --yes
    done
}

publish() {
  local flags tag work key query
  tag="$(platform_tag)"
  if fetch; then
    return 0
  fi
  build
  bazel_flags
  work="$(mktemp -d)"
  query="$(printf ' + deps(%s)' "${tools[@]}")"
  query="${query# + } + buildfiles(${query# + })"
  {
    echo
    bazel query "${flags[@]}" --output=package "$query"
  } | grep -v '^@' | sort -u >"$work/gate-tools-$tag-dirs.txt"
  key="$(tree_key "$work/gate-tools-$tag-dirs.txt")"
  tar -cf "$work/gate-tools-$tag-$key.tar" -C "$bin" "${files[@]}"
  sha256sum "$work/gate-tools-$tag-$key.tar" | cut -d' ' -f1 >"$work/gate-tools-$tag-$key.tar.sha256"
  gh release view "$release" >/dev/null 2>&1 ||
    gh release create "$release" --prerelease --title "Gate tools" --notes "Prebuilt gate tools keyed by the content of their inputs. Published by ci.yml." --target "${GITHUB_SHA:-main}" ||
    gh release view "$release" >/dev/null
  gh release upload "$release" --clobber "$work/gate-tools-$tag-$key.tar"
  gh release upload "$release" --clobber "$work/gate-tools-$tag-$key.tar.sha256"
  gh release upload "$release" --clobber "$work/gate-tools-$tag-dirs.txt"
  prune
  rm -rf "$work"
}

case "${1:-}" in
install) fetch || build ;;
fetch) fetch ;;
build) build ;;
publish) publish ;;
*)
  echo "usage: gate_tools.sh install|fetch|build|publish" >&2
  exit 2
  ;;
esac
