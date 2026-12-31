#!/usr/bin/env bash
set -euo pipefail
scripts="$(realpath "$0")"
scripts="${scripts%/*}"
tag="${RELEASE_TAG:?}"
source="rules_dx-${tag#v}.tar.gz"
mkdir -p verify
gh release download "${tag}" --pattern "${source}" --pattern "${source}.sha256" --pattern "${source}.intoto.jsonl" --dir verify
gh release download "${tag}" --repo "${GITHUB_REPOSITORY:?}_prebuilts" --pattern 'dx-*' --dir verify
(cd verify && sha256sum -c "${source}.sha256")
bash "${scripts}/check_sums.sh" verify
tar -xzf verify/dx-linux-x86_64.tar.gz -C verify dx
verify/dx --version
