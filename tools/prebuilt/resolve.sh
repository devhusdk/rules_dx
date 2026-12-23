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
pins=cli/prebuilt/prebuilt.json
prebuilts="$(sed -nE "s#^.*\"https://github\.com/${owner}/([A-Za-z0-9._-]+)/releases/download/.*\$#\1#p" "$pins")"
if [[ ! "$prebuilts" =~ ^[A-Za-z0-9._-]+$ ]]; then
  fail "${pins} does not name exactly one release URL of a ${owner} repository"
fi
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
  echo "prebuilts=$prebuilts"
} >> "${GITHUB_OUTPUT:?}"
