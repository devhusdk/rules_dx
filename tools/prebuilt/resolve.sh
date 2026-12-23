#!/usr/bin/env bash
set -euo pipefail
repository="${GITHUB_REPOSITORY:?}"
if [ "${GITHUB_REF:?}" != refs/heads/main ]; then
  echo "::error::this run is on ${GITHUB_REF}; dispatch prebuilt.yml with --ref main and name the branch to build with -f branch=<branch>"
  exit 1
fi
commit="$(
  gh api graphql \
    -F query=@- \
    -f owner="${repository%%/*}" \
    -f name="${repository#*/}" \
    -f ref="refs/heads/${BRANCH:?}" \
    --jq '.data.repository.ref.target.oid // ""' << 'QUERY'
query($owner: String!, $name: String!, $ref: String!) {
  repository(owner: $owner, name: $name) { ref(qualifiedName: $ref) { target { oid } } }
}
QUERY
)"
if [ -z "$commit" ]; then
  echo "::error::${repository} has no branch ${BRANCH}"
  exit 1
fi
echo "commit=$commit" >> "${GITHUB_OUTPUT:?}"
