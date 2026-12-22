#!/usr/bin/env bash
set -euo pipefail
tag="${RELEASE_TAG:?}"
repo="${GITHUB_REPOSITORY:?}"
platform_list="$(jq -r '.[]' <<< "${PLATFORMS:?}")"
mapfile -t platforms <<< "${platform_list}"
files=(dx-sha256sums.txt dx-gazelle-sha256sums.txt dx-jar-sha256sums.txt dx-haskell-sha256sums.txt dx-tool-sha256sums.txt dx-prebuilt-sha256sums.txt)
for platform in "${platforms[@]}"; do
  asset="dx-${platform/_/-}"
  case "${platform}" in
    windows_*) files+=("${asset}.zip" "${asset}.zip.spdx.json" "${asset}-pdb.zip" "${asset}-pdb.zip.spdx.json") ;;
    *) files+=("${asset}.tar.gz" "${asset}.tar.gz.spdx.json") ;;
  esac
done
for file in "${files[@]}"; do
  gh attestation verify "out/${file}" \
    --bundle out/dx-sha256sums.txt.sigstore.json \
    --repo "${repo}" \
    --cert-identity "https://github.com/${repo}/.github/workflows/release.yml@refs/tags/${tag}" \
    --cert-oidc-issuer https://token.actions.githubusercontent.com \
    --source-ref "refs/tags/${tag}" \
    --deny-self-hosted-runners
done
