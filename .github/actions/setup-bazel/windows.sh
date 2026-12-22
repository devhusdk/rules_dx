#!/usr/bin/env bash
set -euo pipefail
if [[ -f "${DX_WINDOWS_MOUNTS:-}/c/Program Files/Git/cmd/git.exe" ]]; then
  echo "BAZEL_SH=C:/Program Files/Git/usr/bin/bash.exe" >> "${GITHUB_ENV:?}"
fi
