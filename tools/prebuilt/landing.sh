#!/usr/bin/env bash
set -euo pipefail
branch="${BRANCH:?}"
commit="${COMMIT:?}"
merged="${1:?usage: landing.sh <new dir>}"
git fetch --quiet origin "$commit"
git worktree add --quiet --detach "$merged" "$commit"
cd "$merged"
archive_inputs() {
  bazel build --lockfile_mode=update //tools/prebuilt:archive_inputs </dev/null
  cat bazel-bin/tools/prebuilt/archive_inputs.json
}
branch_inputs="$(archive_inputs)"
git checkout --quiet --force --detach refs/remotes/origin/main
pins=cli/prebuilt/prebuilt.json
if ! git \
  -c user.name=dx \
  -c user.email=dx@localhost \
  merge --quiet --no-edit "refs/remotes/origin/${branch}"; then
  next="dispatch again: ${pins} changed since this run built ${branch}, so its pins may not apply."
  if git diff --quiet "refs/remotes/origin/${branch}...refs/remotes/origin/main" -- "$pins" &&
    git diff --quiet "$commit" "refs/remotes/origin/${branch}" -- "$pins"; then
    next="re-run the failed jobs: they pin the same builds unless ${pins} changes first."
  fi
  echo "::error::${branch} conflicts with main, so nobody can tell which archives it needs once it is merged. Merge main into ${branch}, then ${next}"
  exit 1
fi
inputs="$(archive_inputs)"
printf 'branch_inputs=%s\ninputs=%s\n' "$branch_inputs" "$inputs" >>"${GITHUB_OUTPUT:?}"
