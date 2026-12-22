#!/usr/bin/env bash
set -euo pipefail
platform="${PLATFORM:?}"
cell="dx-${platform/_/-}"
extension=tar.gz
if [[ ${platform} == windows_* ]]; then
  extension=zip
fi
{
  echo "CELL=${cell}"
  echo "ARCHIVE=${cell}.${extension}"
  echo "KEY=${platform/arm64/aarch64}"
} >> "${GITHUB_ENV:?}"
