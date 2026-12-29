#!/usr/bin/env bash
set -euo pipefail
usage="usage: stdlib.sh build <out dir> | compare <dir> <platforms JSON>"
digests=(stdlib_bytecode_linux_x86_64 stdlib_bytecode_windows_x86_64)
mode="${1:?${usage}}"
dir="${2:?${usage}}"
shift 2
case "$mode" in
build)
  startup=(--noexperimental_remote_repo_contents_cache)
  bazel "${startup[@]}" build \
    --lockfile_mode=error \
    --remote_cache= \
    --remote_executor= \
    --remote_downloader= \
    --disk_cache= \
    --repository_cache= \
    --repo_contents_cache= \
    "${digests[@]/#///python/tests:}" </dev/null
  bin="$(bazel "${startup[@]}" info bazel-bin </dev/null)"
  bin="${bin%$'\r'}"
  mkdir -p "$dir"
  for digest in "${digests[@]}"; do
    rm -f "${dir}/${digest}.sha256"
    cp "${bin}/python/tests/${digest}.sha256" "${dir}/"
  done
  ;;
compare)
  platform_list="${1:?${usage}}"
  IFS=, read -r -a platforms <<<"${platform_list//[][\"]/}"
  artifacts=()
  for build in first second; do
    for platform in "${platforms[@]}"; do
      artifacts+=("stdlib-${build}-${platform}")
    done
  done
  reference="${artifacts[0]}"
  status=0
  for artifact in "${artifacts[@]}"; do
    for digest in "${digests[@]}"; do
      if ! cmp "${dir}/${reference}/${digest}.sha256" "${dir}/${artifact}/${digest}.sha256"; then
        echo "stdlib.sh: ${digest} of ${artifact} differs from ${reference}" >&2
        status=1
      fi
    done
  done
  exit "$status"
  ;;
*)
  echo "$usage" >&2
  exit 2
  ;;
esac
