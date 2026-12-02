#!/usr/bin/env bash
set -u
interval="${DISK_WATCH_INTERVAL:-120}"
floor_kb="${DISK_WATCH_FLOOR_KB:-4000000}"
temp="${RUNNER_TEMP:-/tmp}"
stopped=
while true; do
  avail="$(df --output=avail -k / | tail -n 1)"
  echo "disk-watch: $(date -u +%H:%M:%S) / has $((avail / 1048576))G free"
  bases=("$HOME"/.bazel/external "$HOME"/.cache/bazel/_bazel_*/*/external /mnt/dx/output_base/external)
  dirs=("$temp/dx-repository-cache" "$temp/dx-repo-contents" /mnt/dx/dx-repository-cache /mnt/dx/dx-repo-contents)
  for external in "${bases[@]}"; do
    [ -d "$external" ] && dirs+=("$external" "${external%/external}/execroot" "${external%/external}/sandbox")
  done
  existing=()
  for dir in "${dirs[@]}"; do
    [ -d "$dir" ] && existing+=("$dir")
  done
  [ "${#existing[@]}" -eq 0 ] || du -xsh "${existing[@]}" 2>/dev/null | sed 's/^/disk-watch:   /'
  if [ -z "$stopped" ] && [ "$avail" -lt "$floor_kb" ]; then
    for external in "${bases[@]}"; do
      [ -d "$external" ] || continue
      du -xs "$external"/* "${external%/external}"/execroot/*/bazel-out/* 2>/dev/null | sort -n | tail -n 30 | sed 's/^/disk-watch: top /'
    done
    echo "::error::/ has under $((floor_kb / 1048576))G free; stopping Bazel so the job can report"
    pkill -x java
    pkill -x bazel
    stopped=1
  fi
  sleep "$interval"
done
