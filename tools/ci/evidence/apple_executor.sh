#!/usr/bin/env bash
set -euo pipefail
mkdir -p "${RUNNER_TEMP:?}/evidence"
{
  sw_vers
  uname -m
  xcode-select -p
  ls -d /Applications/Xcode*.app
  base="$(bazel info output_base || true)"
  for repo in "${base}"/external/*local_config_xcode*; do
    [[ -f ${repo}/BUILD ]] || continue
    echo "Bazel Xcode detection: ${repo}"
    grep -E '^ *(name|version|default_[a-z_]*version|aliases) *=' "${repo}/BUILD" || true
  done
} 2>&1 | tee "${RUNNER_TEMP}/evidence/executor.txt"
