#!/usr/bin/env bash
set -euo pipefail
build="$1"
out="$2"
mkdir -p "$out"
targets=(//tools/prebuilt:weeder_windows_x86_64_fingerprint)
startup=(--noexperimental_remote_repo_contents_cache)
options=(--lockfile_mode=error --remote_cache= --remote_executor= --remote_downloader= --disk_cache= --repository_cache= --repo_contents_cache=)
if [ "$build" = second ]; then
  install_base="$(bazel info install_base </dev/null)"
  install_base="${install_base%$'\r'}"
  bazel shutdown </dev/null
  user_root="${install_base%/install/*}"
  base="$(mktemp -d "${user_root}/second.XXXXXX")"
  startup+=("--output_user_root=${user_root}" "--output_base=${base}" --nohome_rc "--bazelrc=${USERPROFILE:-${HOME:?}}/.bazelrc")
  mkdir -p "${out}.home"
  export HOME="${out}.home" USERPROFILE="${out}.home" USER=dx-other LOGNAME=dx-other USERNAME=dx-other LANG=POSIX TZ=DXT-5:45
fi
bazel "${startup[@]}" build "${options[@]}" --output_groups=default,manifest,hashed "${targets[@]}" </dev/null
execroot="$(bazel "${startup[@]}" info "${options[@]}" execution_root </dev/null)"
execroot="${execroot%$'\r'}"
find "$execroot/bazel-out" \( -name 'dx-*.manifest' -o -name 'dx-*.fingerprint' \) -exec cp {} "$out/" \;
for name in "$out"/*.manifest; do
  python -I tools/prebuilt/diag_hash.py "$execroot" "$name" "${name%.manifest}.files"
done
echo "$execroot" >"$out/roots.txt"
