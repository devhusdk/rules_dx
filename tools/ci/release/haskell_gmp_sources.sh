#!/usr/bin/env bash
set -euo pipefail
out="${RUNNER_TEMP:?}/haskell-out"
pins=haskell/pins.json
cp haskell/private/toolchain/lgpl-3.0.txt "${out}/dx-haskell-gmp-LICENSE"
for source in "gmp_source dx-haskell-gmp-source.tar.xz" "gmp_source_patch dx-haskell-gmp-source.patch" "gmp_ghc_source dx-haskell-gmp-ghc-source.tar.xz"; do
  pin="${source%% *}"
  asset="${source#* }"
  sha256="$(jq -r --arg pin "${pin}" '.archives[$pin].sha256' "${pins}")"
  urls="$(jq -r --arg pin "${pin}" '.archives[$pin].urls[]' "${pins}")"
  while read -r url; do
    if curl --fail --silent --show-error --location --retry 3 --retry-all-errors --connect-timeout 30 -o "${out}/${asset}" "${url}" &&
      sha256sum --check --status <<< "${sha256}  ${out}/${asset}"; then
      break
    fi
    echo "::warning::${url} did not serve ${asset} with the ${pins} ${pin} sha256"
    rm -f "${out}/${asset}"
  done <<< "${urls}"
  if [[ ! -f ${out}/${asset} ]]; then
    echo "no ${pins} ${pin} url served ${asset} with its sha256" >&2
    exit 1
  fi
done
