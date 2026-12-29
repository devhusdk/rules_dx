#!/usr/bin/env bash
set -uo pipefail
build="$1"
out="$2"
mkdir -p "$out"
install_base="$(bazel info install_base </dev/null)"
install_base="${install_base%$'\r'}"
user_root="${install_base%/install/*}"
TOOLS=weeder bash tools/prebuilt/build.sh "$build" "$out/stage"
status=$?
find "$user_root" -path '*/tools/prebuilt/dx-weeder-windows-x86_64.manifest' | while read -r manifest; do
  cp "$manifest" "$out/"
  python -I tools/prebuilt/diag_hash.py "${manifest%%/bazel-out/*}" "$manifest" "$out/dx-weeder.files"
done
cp "$out"/stage/*.fingerprint "$out/"
rm -rf "$out/stage"
echo "build.sh exit $status"
