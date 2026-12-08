#!/usr/bin/env bash
set -euo pipefail
dx=${DX_CHECK_BIN:-dx}
read -ra scope <<< "${SCOPE-}"
shards=${CHECK_SHARDS:-1}
if [ "$shards" -gt 1 ]; then
  shard=${CHECK_SHARD:?CHECK_SHARD is the shard index when CHECK_SHARDS is above 1}
  if [ "${SCOPE-}" != "//..." ] || [ "$shards" -gt 4 ] || [ "$shard" -ge "$shards" ]; then
    echo "check.sh: CHECK_SHARDS splits //... into at most 4 shards, got SCOPE='${SCOPE-}' shard $shard of $shards" >&2
    exit 2
  fi
  here=$(cd "$(dirname "$0")" && pwd)
  ignored=$(grep -v '^#' .bazelignore | grep -v / | grep . || true)
  # Four groups: tools/ci/shards.txt pins the big directories, the rest go round-robin.
  # Group g runs in shard g % CHECK_SHARDS, so every package lands in exactly one shard.
  read -ra scope <<< "$({
    cat "$here/shards.txt"
    echo ---
    git ls-files -- '*/BUILD' '*/BUILD.bazel' | cut -d/ -f1 | sort -u | grep -vxF -e "$ignored" -e ---
  } | awk -v shard="$shard" -v shards="$shards" '
    $0 == "---" { rest = 1; print_dir("", 0); next }
    !rest { pinned[$2] = $1; next }
    { print_dir($0, 1) }
    function print_dir(dir, named) {
      group = (dir in pinned) ? pinned[dir] : next_group++ % 4
      if (group % shards == shard) printf "%s ", named ? "//" dir "/..." : "//:all"
    }')"
fi
read -ra build <<< "--lockfile_mode=error --allow_analysis_cache_discard=false ${BAZEL_CONFIG-} ${BB_ARGS-}"
read -ra select <<< "${TESTS-} --keep_going"
dx_settings=(--@rules_dx//config:clippy_output_diagnostics=true --@rules_dx//config:rustc_output_diagnostics=true)
export DX_LAUNCHER_BAZEL_FLAGS="${build[*]} ${dx_settings[*]}"
exec "${dx}" check ${scope[@]+"${scope[@]}"} -- "${build[@]}" "${select[@]}" < /dev/null
