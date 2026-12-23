#!/usr/bin/env bash
set -euo pipefail
out="${1:?usage: build_twice.sh <stage dir>}"
bash "${BASH_SOURCE[0]%/*}/build.sh" "${out}.first"
base="$(bazel info output_base < /dev/null | tr -d '\r')"
bazel clean --expunge < /dev/null
BAZEL_CONFIG="" BB_ARGS="" BUILDBUDDY_API_KEY="" bazel \
  "--output_base=${base}-second" \
  --noexperimental_remote_repo_contents_cache \
  run \
  --lockfile_mode=error \
  --remote_cache= \
  --remote_executor= \
  --remote_downloader= \
  --disk_cache= \
  --repository_cache= \
  --repo_contents_cache= \
  //tools/prebuilt:stage -- "${out}.second" < /dev/null
if ! diff --recursive --brief "${out}.first" "${out}.second"; then
  echo "::error::a build without any cache made other files than the first build, so nothing is staged; the lines above name them"
  exit 1
fi
mv "${out}.second" "$out"
