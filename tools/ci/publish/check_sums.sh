#!/usr/bin/env bash
set -euo pipefail
cd "${1:?usage: check_sums.sh DIR}"
for manifest in dx-sha256sums.txt dx-gazelle-sha256sums.txt dx-jar-sha256sums.txt dx-haskell-sha256sums.txt dx-tool-sha256sums.txt; do
  sha256sum -c "${manifest}"
done
