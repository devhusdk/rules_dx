#!/usr/bin/env bash
set -euo pipefail
cd "${1:?usage: check_sums.sh DIR}"
while read -r _ name; do
  if [[ -e ${name} ]]; then
    continue
  fi
  if [[ -e ${name}.tar.gz ]]; then
    tar -xzOf "${name}.tar.gz" dx >"${name}"
  elif [[ -e ${name}.zip ]]; then
    unzip -p "${name}.zip" dx.exe >"${name}"
  fi
done <dx-sha256sums.txt
for manifest in dx-sha256sums.txt dx-gazelle-sha256sums.txt dx-jar-sha256sums.txt dx-haskell-sha256sums.txt dx-tool-sha256sums.txt; do
  sha256sum -c "${manifest}"
done
