#!/usr/bin/env bash
set -euo pipefail
tag="${RELEASE_TAG:?}"
repo="${GITHUB_REPOSITORY:?}"
source="rules_dx-${tag#v}.tar.gz"
identity="https://github.com/${repo}/.github/workflows/release.yml@refs/tags/${tag}"
issuer=https://token.actions.githubusercontent.com
bazel build //deploy/private/release/cosign --noshow_progress
cosign_file="$(bazel cquery --output=files //deploy/private/release/cosign)"
execution_root="$(bazel info execution_root)"
cosign="${execution_root}/${cosign_file}"
mkdir -p tampered
with_gh() {
  gh attestation verify "$1" \
    --bundle "$2" \
    --repo "${repo}" \
    --cert-identity "${identity}" \
    --cert-oidc-issuer "${issuer}" \
    --source-ref "refs/tags/${tag}" \
    --deny-self-hosted-runners
}
with_cosign() {
  "${cosign}" verify-blob-attestation \
    --type https://slsa.dev/provenance/v1 \
    --bundle "$2" \
    --certificate-identity "${identity}" \
    --certificate-oidc-issuer "${issuer}" \
    "$1"
}
check() {
  local file=$1 bundle="verify/$2" tool
  cp "verify/${file}" "tampered/${file}"
  printf '\xff' | dd of="tampered/${file}" bs=1 seek=0 conv=notrunc status=none
  for tool in gh cosign; do
    "with_${tool}" "verify/${file}" "${bundle}"
    if "with_${tool}" "tampered/${file}" "${bundle}"; then
      echo "::error::${tool} accepted tampered/${file}"
      exit 1
    fi
  done
}
check dx-linux-x86_64.tar.gz dx-sha256sums.txt.sigstore.json
check "${source}" "${source}.intoto.jsonl"
echo "- \`gh attestation verify\` and \`cosign\`: \`dx-linux-x86_64.tar.gz\` and \`${source}\` verified; a one-byte change to each was rejected" >>"${GITHUB_STEP_SUMMARY:?}"
