#!/usr/bin/env bash
set -euo pipefail
branch="${BRANCH:?}"
merged="${1:?usage: landing.sh <new dir>}"
git worktree add --quiet --detach "$merged" refs/remotes/origin/main
cd "$merged"
if ! git \
  -c user.name=dx \
  -c user.email=dx@localhost \
  merge --quiet --no-edit "refs/remotes/origin/${branch}"; then
  echo "::error::${branch} conflicts with main, so nobody can tell which archives it needs once it is merged. Merge main into ${branch}, then re-run the failed jobs: the builds stay."
  exit 1
fi
bazel build --lockfile_mode=update //tools/prebuilt:archive_inputs < /dev/null
inputs="$(cat bazel-bin/tools/prebuilt/archive_inputs.json)"
echo "inputs=$inputs" >> "${GITHUB_OUTPUT:?}"
