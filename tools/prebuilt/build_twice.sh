#!/usr/bin/env bash
set -euo pipefail
out="${1:?usage: build_twice.sh <stage dir>}"
stage=//tools/prebuilt:stage
read -ra options <<< "--lockfile_mode=error ${BAZEL_CONFIG-} ${BB_ARGS-}"
echo "first build, which may read the caches"
date -u
bazel test "${options[@]}" --keep_going //tools/prebuilt:recipe_tests < /dev/null
bazel run "${options[@]}" --keep_going "$stage" -- "${out}.first" < /dev/null
install_base="$(bazel info install_base < /dev/null)"
install_base="${install_base%$'\r'}"
bazel clean --expunge < /dev/null
user_root="${install_base%/install/*}"
base="$(mktemp -d "${user_root}/second.XXXXXX")"
home_rc="${USERPROFILE:-${HOME:?}}/.bazelrc"
echo "second build, without a cache in ${base}"
date -u
mkdir -p "${out}.home"
env -u BAZEL_CONFIG -u BB_ARGS -u BUILDBUDDY_API_KEY \
  HOME="${out}.home" USERPROFILE="${out}.home" \
  USER=dx-other LOGNAME=dx-other USERNAME=dx-other \
  LANG=POSIX TZ=DXT-5:45 \
  bazel \
  "--output_user_root=${user_root}" \
  "--output_base=${base}" \
  --nohome_rc \
  "--bazelrc=${home_rc}" \
  --noexperimental_remote_repo_contents_cache \
  run \
  --lockfile_mode=error \
  --keep_going \
  --remote_cache= \
  --remote_executor= \
  --remote_downloader= \
  --disk_cache= \
  --repository_cache= \
  --repo_contents_cache= \
  "$stage" -- "${out}.second" < /dev/null
echo "compare the files of both builds"
date -u
if ! diff --recursive --brief "${out}.first" "${out}.second"; then
  echo "::error::the second build, which reads no cache, made other files than the first, so nothing is staged; the lines above name them"
  exit 1
fi
mv "${out}.second" "$out"
