#!/usr/bin/env bash
set -euo pipefail
usage="usage: build.sh <first|second> <stage dir>"
build="${1:?${usage}}"
out="${2:?${usage}}"
startup=(--noexperimental_remote_repo_contents_cache)
options=(
  --lockfile_mode=error
  --keep_going
  --remote_cache=
  --remote_executor=
  --remote_downloader=
  --disk_cache=
  --repository_cache=
  --repo_contents_cache=
)
case "$build" in
first)
  bazel "${startup[@]}" test "${options[@]}" //tools/prebuilt:recipe_tests </dev/null
  ;;
second)
  install_base="$(bazel info install_base </dev/null)"
  install_base="${install_base%$'\r'}"
  bazel shutdown </dev/null
  user_root="${install_base%/install/*}"
  base="$(mktemp -d "${user_root}/second.XXXXXX")"
  startup+=(
    "--output_user_root=${user_root}"
    "--output_base=${base}"
    --nohome_rc
    "--bazelrc=${USERPROFILE:-${HOME:?}}/.bazelrc"
  )
  mkdir -p "${out}.home"
  export HOME="${out}.home" USERPROFILE="${out}.home"
  export USER=dx-other LOGNAME=dx-other USERNAME=dx-other
  export LANG=POSIX TZ=DXT-5:45
  ;;
*)
  echo "$usage" >&2
  exit 2
  ;;
esac
if [ -n "${TOOLS-}" ]; then
  options+=("--//tools/prebuilt:tools=${TOOLS// /}")
fi
bazel "${startup[@]}" run "${options[@]}" //tools/prebuilt:stage -- "$out" </dev/null
bazel "${startup[@]}" build "${options[@]}" --output_groups=manifest //tools/prebuilt:recipes_fingerprints </dev/null
bin="$(bazel "${startup[@]}" info "${options[@]}" bazel-bin </dev/null)"
execroot="$(bazel "${startup[@]}" info "${options[@]}" execution_root </dev/null)"
find "${bin%$'\r'}/tools/prebuilt" -name '*.manifest' -exec cp {} "$out/" \;
cd "${execroot%$'\r'}"
grep -h '^file ' "$out"/*.manifest | cut -c6- | tr -d '\r' | while read -r path; do
  if [ -d "$path" ]; then
    find -L "$path" -type f -exec sha256sum {} +
  else
    sha256sum "$path"
  fi
done >"$out/inputs.sha256" || true
