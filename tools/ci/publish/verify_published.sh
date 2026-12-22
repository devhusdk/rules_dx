#!/usr/bin/env bash
set -euo pipefail
tag="${RELEASE_TAG:?}"
source="rules_dx-${tag#v}.tar.gz"
bazel build //deploy/private/release/cosign --noshow_progress
mkdir -p tampered
check() {
  local file=$1 bundle=$2
  verify/dx security --verify "verify/${file}" --repo "${GITHUB_REPOSITORY:?}" --bundle "verify/${bundle}"
  cp "verify/${file}" "tampered/${file}"
  printf '\xff' | dd of="tampered/${file}" bs=1 seek=0 conv=notrunc status=none
  if verify/dx security --verify "tampered/${file}" --repo "${GITHUB_REPOSITORY}" --bundle "verify/${bundle}"; then
    echo "::error::dx security --verify accepted tampered/${file}"
    exit 1
  fi
}
check dx-linux-x86_64.tar.gz dx-sha256sums.txt.sigstore.json
check "${source}" "${source}.intoto.jsonl"
echo "- \`dx security --verify\`: \`dx-linux-x86_64.tar.gz\` and \`${source}\` verified; a one-byte change to each was rejected" >> "${GITHUB_STEP_SUMMARY:?}"
