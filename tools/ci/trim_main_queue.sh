#!/usr/bin/env bash
# Keeps the queue of main runs short while the runners are saturated. Every push to main has its own concurrency
# group, so a run is never replaced. This run cancels the older runs that have started no check job, except the
# oldest of them, which is the next to start: it is not starved by merges that arrive faster than it gets a runner,
# so a main run always finishes. A run with a check job under way is never touched.
set -euo pipefail
workflow=${GITHUB_WORKFLOW_REF%@*}
api=repos/$GITHUB_REPOSITORY
older=$(gh api "$api/actions/workflows/${workflow##*/}/runs?branch=$GITHUB_REF_NAME&event=push&per_page=100" \
  --jq '.workflow_runs[] | select(.status != "completed") | .id' | sort -n)
waiting=()
for id in $older; do
  if ((id >= GITHUB_RUN_ID)); then
    continue
  fi
  started=$(gh api "$api/actions/runs/$id/jobs?per_page=100" \
    --jq '[.jobs[] | select(.name | startswith("check")) | select(.status != "queued" and .status != "waiting" and .status != "pending")] | length')
  if ((started == 0)); then
    waiting+=("$id")
  fi
done
for id in "${waiting[@]:1}"; do
  gh run cancel "$id" --repo "$GITHUB_REPOSITORY" || echo "run $id could not be cancelled; it may have finished" >&2
done
