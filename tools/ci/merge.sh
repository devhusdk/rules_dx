#!/usr/bin/env bash
set -euo pipefail
number="${1:?usage: merge.sh <pull request number>}"
uncommitted=$(git status --porcelain)
if [[ -n $uncommitted ]]; then
  echo "merge.sh: commit your changes first" >&2
  exit 1
fi
git fetch --quiet origin main
git merge --quiet --no-edit FETCH_HEAD
changed=$(git diff --name-only --diff-filter=d FETCH_HEAD HEAD)
if [[ -z $changed ]]; then
  echo "merge.sh: nothing here differs from main" >&2
  exit 1
fi
files=()
while IFS= read -r file; do
  files+=("$file")
done <<<"$changed"
if ! dx format "${files[@]}"; then
  echo "merge.sh: not merged. Run dx check --apply on the files above, commit, and run this again" >&2
  exit 1
fi
head=$(git rev-parse HEAD)
git push --quiet origin HEAD
pull="repos/devhusdk/rules_dx/pulls/$number"
for ((tries = 0; tries < 30; tries++)); do
  seen=$(gh api "$pull" --jq .head.sha)
  [[ $seen != "$head" ]] || break
  sleep 1
done
gh api -X PUT "$pull/merge" -f merge_method=squash -f sha="$head"
