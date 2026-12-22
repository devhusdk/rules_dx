#!/usr/bin/env bash
set -euo pipefail
cd out
manifests=(dx-sha256sums.txt dx-gazelle-sha256sums.txt dx-jar-sha256sums.txt dx-haskell-sha256sums.txt dx-tool-sha256sums.txt dx-prebuilt-sha256sums.txt)
{
  cat "${manifests[@]}"
  sha256sum "${manifests[@]}"
} > "${RUNNER_TEMP:?}/subjects.txt"
