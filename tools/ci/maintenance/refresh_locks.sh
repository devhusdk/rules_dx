#!/usr/bin/env bash
set -euo pipefail
read -ra options <<< "--allow_analysis_cache_discard=false ${BAZEL_CONFIG-} ${BB_ARGS-}"
exec dx generate --apply -- "${options[@]}" < /dev/null
