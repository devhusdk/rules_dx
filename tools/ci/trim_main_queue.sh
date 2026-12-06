#!/usr/bin/env bash
# Cancels the older push runs that have started no check job, except the oldest of them. Never fails the job: the
# trim is an optimization and a failed API call only leaves the queue as it is.
set -uo pipefail
workflow=${GITHUB_WORKFLOW_REF%@*}
api=repos/$GITHUB_REPOSITORY

# Succeeds when no check job of run $1 has left the queue.
not_started() {
  local started
  started=$(gh api "$api/actions/runs/$1/jobs?per_page=100" \
    --jq '[.jobs[] | select(.name | startswith("check")) | select(.status | IN("queued", "waiting", "pending", "requested") | not)] | length') || return 1
  [[ $started == 0 ]]
}

# A re-run (attempt above 1) was asked for by a person, so it is left alone.
ids=$(gh api "$api/actions/workflows/${workflow##*/}/runs?branch=$GITHUB_REF_NAME&event=push&per_page=100" \
  --jq ".workflow_runs[] | select(.status != \"completed\" and .run_attempt == 1 and .id < $GITHUB_RUN_ID) | .id" | sort -n) || exit 0
waiting=()
for id in $ids; do
  if not_started "$id"; then
    waiting+=("$id")
  fi
done
for id in "${waiting[@]:1}"; do
  # Checked again right before the cancel: a check job may have been given a runner since the first look.
  if not_started "$id"; then
    gh run cancel "$id" --repo "$GITHUB_REPOSITORY" || echo "run $id could not be cancelled" >&2
  fi
done
exit 0
