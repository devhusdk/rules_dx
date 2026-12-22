#!/usr/bin/env bash
set -euo pipefail
tag="${TAG:?}"
repo="${GITHUB_REPOSITORY:?}"
source="rules_dx-${tag#v}.tar.gz"
cd "${RUNNER_TEMP:?}/consumer"
verify() {
  gh attestation verify "$1" \
    --bundle "$2" \
    --repo "${repo}" \
    --cert-identity "https://github.com/${repo}/.github/workflows/release.yml@refs/tags/${tag}" \
    --cert-oidc-issuer https://token.actions.githubusercontent.com \
    --source-ref "refs/tags/${tag}" \
    --deny-self-hosted-runners
}
verify "${ARCHIVE:?}" dx-sha256sums.txt.sigstore.json
verify "${source}" "${source}.intoto.jsonl"
