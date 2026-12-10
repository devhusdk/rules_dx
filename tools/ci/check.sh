#!/usr/bin/env bash
set -euo pipefail
dx=${DX_CHECK_BIN:-dx}
read -ra scope <<< "${SCOPE-}"
shards=${CHECK_SHARDS:-1}
if [[ ${shards} -gt 1 ]]; then
  shard=${CHECK_SHARD:?CHECK_SHARD is the shard index when CHECK_SHARDS is above 1}
  if [[ ${SCOPE-} != "//..." || ${shards} -gt 4 || ${shard} -ge ${shards} ]]; then
    echo "check.sh: CHECK_SHARDS splits //... into at most 4 shards, got SCOPE='${SCOPE-}' shard ${shard} of ${shards}" >&2
    exit 2
  fi
  here=$(cd "$(dirname "$0")" && pwd)
  work=$(mktemp -d)
  grep -v '^#' .bazelignore | sed 's:/$::' | grep -v / | grep . > "${work}/ignored" || true
  {
    cat "${here}/shards.txt"
    echo ---
    git ls-files -- '*/BUILD' '*/BUILD.bazel' | cut -d/ -f1 | sort -u | grep -vxF -f "${work}/ignored" -e ---
  } | awk -v shard="${shard}" -v shards="${shards}" '
    $0 == "---" { rest = 1; print_dir("", 0); next }
    !rest { pinned[$2] = $1; next }
    { print_dir($0, 1) }
    function print_dir(dir, named) {
      group = (dir in pinned) ? pinned[dir] : next_group++ % 4
      if (group % shards == shard) printf "%s ", named ? "//" dir "/..." : "//:all"
    }' > "${work}/scope"
  read -ra scope <<< "$(< "${work}/scope")"
  rm -rf "${work}"
fi
read -ra build <<< "--lockfile_mode=error --allow_analysis_cache_discard=false ${BAZEL_CONFIG-} ${BB_ARGS-}"
read -ra select <<< "${TESTS-} --keep_going"
dx_settings=(--@rules_dx//config:clippy_output_diagnostics=true --@rules_dx//config:rustc_output_diagnostics=true)
export DX_LAUNCHER_BAZEL_FLAGS="${build[*]} ${dx_settings[*]}"
if [[ ${shards} -le 1 ]]; then
  exec "${dx}" check ${scope[@]+"${scope[@]}"} -- "${build[@]}" "${select[@]}" < /dev/null
fi
check_status=0
test_status=0
"${dx}" check "${scope[@]}" -- "${build[@]}" "${select[@]}" < /dev/null || check_status=$?
"${dx}" test "${scope[@]}" -- "${build[@]}" "${select[@]}" < /dev/null || test_status=$?
exit $((check_status ? check_status : test_status))
