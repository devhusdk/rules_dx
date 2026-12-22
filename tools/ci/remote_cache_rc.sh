#!/usr/bin/env bash
set -euo pipefail
if [[ -z ${BB_ARGS-} ]]; then
  echo "::warning::BUILDBUDDY_API_KEY is not set, so this job runs without the remote cache and may time out."
  exit 0
fi
printf 'common %s\n' "${BAZEL_CONFIG:?}" "${BB_ARGS}" >> user.bazelrc
