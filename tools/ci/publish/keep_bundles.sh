#!/usr/bin/env bash
set -euo pipefail
version="${RELEASE_TAG:?}"
version="${version#v}"
cp "${BUNDLE_PATH:?}" out/dx-sha256sums.txt.sigstore.json
cp "${SOURCE_BUNDLE_PATH:?}" "out/rules_dx-${version}.tar.gz.intoto.jsonl"
cp "${DOCS_BUNDLE_PATH:?}" "out/rules_dx-${version}.docs.tar.gz.intoto.jsonl"
