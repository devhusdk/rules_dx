#!/usr/bin/env bash
set -euo pipefail
repository="${GITHUB_REPOSITORY:?}"
owner="${repository%%/*}"
fail() {
  echo "::error::$1"
  exit 1
}
if [ "${GITHUB_REF:?}" != refs/heads/main ]; then
  fail "this run is on ${GITHUB_REF}; dispatch prebuilt.yml with --ref main and name the branch to build with -f branch=<branch>"
fi
if [ "${BRANCH:?}" = main ]; then
  fail "the pins reach main only through a pull request; create a branch, dispatch with -f branch=<branch> and open a pull request for it"
fi
prebuilts="$(bash "$(dirname "$0")/release_repo.sh" "$owner")"
commit="$(
  gh api graphql \
    -F query=@- \
    -f owner="$owner" \
    -f name="${repository#*/}" \
    -f ref="refs/heads/${BRANCH}" \
    --jq '.data.repository.ref.target.oid // ""' << 'QUERY'
query($owner: String!, $name: String!, $ref: String!) {
  repository(owner: $owner, name: $name) { ref(qualifiedName: $ref) { target { oid } } }
}
QUERY
)"
if [ -z "$commit" ]; then
  fail "${repository} has no branch ${BRANCH}"
fi
{
  echo "commit=$commit"
  echo "$prebuilts"
} >> "${GITHUB_OUTPUT:?}"
