#!/usr/bin/env bash
set -euo pipefail
cutoff="$(date -u -d '1 day ago' +%Y-%m-%dT%H:%M:%SZ)"
issues="$(gh issue list --state open --limit 1000 --json number,title,labels,createdAt,isPinned \
  --jq ".[] | select(.createdAt < \"${cutoff}\") | select(.isPinned | not) | select([.labels[].name | test(\"^P[0-3]\$\")] | any | not) | \"#\(.number) \(.title)\"")"
found=()
if [[ -n ${issues} ]]; then
  mapfile -t found <<< "${issues}"
fi
{
  echo "### Open issues without P0 to P3 (created before ${cutoff}): ${#found[@]}"
  echo
  for issue in "${found[@]}"; do
    echo "- ${issue}"
  done
} >> "${GITHUB_STEP_SUMMARY:?}"
for issue in "${found[@]}"; do
  echo "::warning title=Unlabelled issue::${issue} needs a P0 to P3 label"
done
