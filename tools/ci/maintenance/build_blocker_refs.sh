#!/usr/bin/env bash
set -euo pipefail
read -ra options <<< "${BAZEL_CONFIG-} ${BB_ARGS-}"
bazel build --noshow_progress "${options[@]}" //tools/ci/producers:blocker_refs
bin="$(bazel info "${options[@]}" bazel-bin)"
echo "BLOCKER_REFS=${bin}/tools/ci/producers/blocker_refs" >> "${GITHUB_ENV:?}"
