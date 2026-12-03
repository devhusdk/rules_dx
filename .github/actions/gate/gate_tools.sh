#!/usr/bin/env bash
set -euo pipefail

release="${GATE_TOOLS_RELEASE:-gate-tools}"
base_url="${GATE_TOOLS_BASE_URL:-https://github.com/${GITHUB_REPOSITORY:-}/releases/download/$release}"
bin="${GATE_TOOLS_BIN:-${RUNNER_TEMP:-/tmp}/dx-bin}"
keep="${GATE_TOOLS_KEEP:-20}"
generate_check=@rules_dx//dx:generate_check

bundle() {
  case "$1" in
  gate-tools)
    tools=(@rules_dx//tools/ci/gate_base:gate_base_bin @rules_dx//dx/launch:dx @rules_dx//tools/ci/producers:producers_bin)
    files=(gate_base_bin dx producers_bin)
    ;;
  generate-check)
    tools=("$generate_check")
    files=(generate_check generate_check.bin)
    ;;
  esac
}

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
  local name="$1" tag work key
  bundle "$name"
  tag="$(platform_tag)" || {
    echo "gate-tools: no prebuilt tools for this host" >&2
    return 1
  }
  work="$(mktemp -d)"
  if ! curl --fail --silent --show-error --location --retry 2 -o "$work/dirs" "$base_url/$name-$tag-dirs.txt"; then
    echo "gate-tools: no published $name yet" >&2
    rm -rf "$work"
    return 1
  fi
  key="$(tree_key "$work/dirs")"
  # The archive and its checksum are independent downloads, so fetch them together.
  curl --fail --silent --show-error --location --retry 2 -o "$work/tools.tar" "$base_url/$name-$tag-$key.tar" &
  tar_pid=$!
  curl --fail --silent --show-error --location --retry 2 -o "$work/tools.sha256" "$base_url/$name-$tag-$key.tar.sha256" &
  sha_pid=$!
  tar_ok=0 sha_ok=0
  wait "$tar_pid" || tar_ok=1
  wait "$sha_pid" || sha_ok=1
  if [ "$tar_ok" != 0 ]; then
    echo "gate-tools: no prebuilt $name for inputs $key" >&2
    rm -rf "$work"
    return 1
  fi
  if [ "$sha_ok" != 0 ]; then
    echo "gate-tools: no $name checksum for inputs $key" >&2
    rm -rf "$work"
    return 1
  fi
  if ! echo "$(cut -d' ' -f1 "$work/tools.sha256")  $work/tools.tar" | sha256sum --check --status; then
    echo "gate-tools: the prebuilt $name archive for $key fails its checksum" >&2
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
      echo "gate-tools: the prebuilt $name archive for $key lacks $file" >&2
      return 1
    }
  done
  echo "gate-tools: using the prebuilt $name for inputs $key"
}

build() {
  local flags bin_dir shown built file
  bundle "$1"
  bazel_flags
  shown="$(bazel build "${flags[@]}" --show_result=100 "${tools[@]}" 2>&1 | tee /dev/stderr)"
  bin_dir="$(bazel info "${flags[@]}" bazel-bin)"
  mkdir -p "$bin"
  if [ "$1" = generate-check ]; then
    build_generate_check "$bin_dir"
    return
  fi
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

build_generate_check() {
  local args
  cp -L "$1/dx/generate_check" "$bin/generate_check.bin"
  mapfile -t args < <(bazel query "${flags[@]}" --output=streamed_jsonproto "$generate_check" | jq -r '.rule.attribute[] | select(.name == "args") | .stringListValue[]')
  [ "${#args[@]}" -gt 0 ] || {
    echo "gate-tools: could not read the args of $generate_check" >&2
    return 1
  }
  {
    echo '#!/usr/bin/env bash'
    printf 'exec "$(dirname "${BASH_SOURCE[0]}")/generate_check.bin"'
    printf ' %q' "${args[@]}"
    echo ' "$@"'
  } >"$bin/generate_check"
  chmod +x "$bin/generate_check"
}

prune() {
  gh release view "$release" --json assets --jq "[.assets[] | select((.name | startswith(\"$1-\")) and (.name | endswith(\".tar\")))] | sort_by(.createdAt) | reverse | .[$keep:] | .[].name" |
    while read -r name; do
      gh release delete-asset "$release" "$name" --yes
      gh release delete-asset "$release" "$name.sha256" --yes
    done
}

publish() {
  local name="$1" flags tag work key query
  tag="$(platform_tag)"
  if fetch "$name"; then
    return 0
  fi
  build "$name"
  bazel_flags
  work="$(mktemp -d)"
  query="$(printf ' + deps(%s)' "${tools[@]}")"
  query="${query# + } + buildfiles(${query# + })"
  {
    echo
    bazel query "${flags[@]}" --output=package "$query"
  } | grep -v '^@' | sort -u >"$work/$name-$tag-dirs.txt"
  key="$(tree_key "$work/$name-$tag-dirs.txt")"
  tar -cf "$work/$name-$tag-$key.tar" -C "$bin" "${files[@]}"
  sha256sum "$work/$name-$tag-$key.tar" | cut -d' ' -f1 >"$work/$name-$tag-$key.tar.sha256"
  gh release view "$release" >/dev/null 2>&1 ||
    gh release create "$release" --prerelease --title "Gate tools" --notes "Prebuilt gate tools keyed by the content of their inputs. Published by ci.yml." --target "${GITHUB_SHA:-main}" ||
    gh release view "$release" >/dev/null
  gh release upload "$release" --clobber "$work/$name-$tag-$key.tar"
  gh release upload "$release" --clobber "$work/$name-$tag-$key.tar.sha256"
  gh release upload "$release" --clobber "$work/$name-$tag-dirs.txt"
  prune "$name"
  rm -rf "$work"
}

install() {
  # The two bundles are independent, so fetch the generate runner while the gate tools download or build.
  local log pid fetched=0
  log="$(mktemp)"
  fetch generate-check >"$log" 2>&1 &
  pid=$!
  fetch gate-tools || build gate-tools
  wait "$pid" || fetched=1
  cat "$log"
  rm -f "$log"
  if [ "$fetched" = 0 ] && [ -n "${GITHUB_OUTPUT:-}" ]; then
    echo "generate_check=$bin/generate_check" >>"$GITHUB_OUTPUT"
  fi
}

case "${1:-}" in
install) install ;;
fetch) fetch "${2:-gate-tools}" ;;
build) build "${2:-gate-tools}" ;;
publish)
  publish gate-tools
  publish generate-check
  ;;
*)
  echo "usage: gate_tools.sh install | fetch [bundle] | build [bundle] | publish" >&2
  exit 2
  ;;
esac
