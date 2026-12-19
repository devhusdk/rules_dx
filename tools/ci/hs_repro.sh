#!/usr/bin/env bash
set -euo pipefail
out=$1
target=@@+cabal+haskell_weeder_hackage_vector//:vector
read -ra flags <<< "--lockfile_mode=error --//config:cross_tests ${BAZEL_CONFIG-} ${BB_ARGS-} --disk_cache= --modify_execution_info=HaskellCabal.*=+no-remote-cache"
root=$(cygpath -u "$RUNNER_TEMP" 2>/dev/null || echo "$RUNNER_TEMP")
for i in 1 2; do
  ob=$root/hs-ob-$i
  bazel --output_base="$ob" build "${flags[@]}" "$target"
  mkdir -p "$out/$i"
  bazel --output_base="$ob" cquery "${flags[@]}" --output=files "deps($target)" | tr -d '\r' | grep '\.a$' | while read -r f; do
    cp "$ob/execroot/_main/$f" "$out/$i/"
  done
  bazel --output_base="$ob" shutdown
  (cd "$out/$i" && sha256sum -- *.a) > "$out/sums-$i.txt"
done
diff "$out/sums-1.txt" "$out/sums-2.txt" && echo "all $(wc -l < "$out/sums-1.txt") archives identical"
