#!/usr/bin/env bash
set -uo pipefail
log="$RUNNER_TEMP/probe-report.txt"
ps="$(cygpath -S)/WindowsPowerShell/v1.0/powershell.exe"
script="$(cygpath -w "$RUNNER_TEMP/probe/probe.ps1")"
id=$(gh api -X POST "repos/$GITHUB_REPOSITORY/check-runs" -f name="$DX_PROBE_NAME" -f head_sha="$GITHUB_SHA" -f status=in_progress --jq .id)
push() {
  tail -c 60000 "$log" | jq -Rs '{output:{title:"probe",summary:"telemetry",text:.}}' | gh api -X PATCH "repos/$GITHUB_REPOSITORY/check-runs/$id" --input - --jq .id
}
drive=D:
if [ -n "${DX_PROBE_BASE-}" ]; then drive=V:; fi
marks=(100 60 30 12 4)
n=0
while true; do
  {
    echo "== $(date -u +%H:%M:%S)"
    df -h C:/ D:/ "$drive/" | tail -n +2
    timeout 60 "$ps" -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "$script"
  } >> "$log" 2>&1
  push
  free=$(($(df --output=avail -k "$drive" | tail -n 1) / 1048576))
  if ((n < ${#marks[@]})) && ((free < marks[n])); then
    while ((n < ${#marks[@]})) && ((free < marks[n])); do n=$((n + 1)); done
    {
      echo "== sizes at $free GB free"
      timeout 900 du -xk --max-depth=3 "$drive/" 2> /dev/null | awk '$1 > 1048576 {printf "%dG %s\n", $1/1048576, $2}' | sort -rn | head -60
    } >> "$log" 2>&1
    push
  fi
  sleep 60
done
