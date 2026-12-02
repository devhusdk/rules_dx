#!/usr/bin/env bash
set -u
interval="${DISK_WATCH_INTERVAL:-120}"
floor_kb="${DISK_WATCH_FLOOR_KB:-4000000}"
temp="${RUNNER_TEMP:-/tmp}"
listed=
while true; do
  avail="$(df --output=avail -k / 2>/dev/null | tail -n 1 | tr -d ' ')"
  if [[ ! "$avail" =~ ^[0-9]+$ ]]; then
    echo "disk-watch: $(date -u +%H:%M:%S) df gave no reading"
  else
    echo "disk-watch: $(date -u +%H:%M:%S) / has $((avail / 1048576))G free"
    if [ "$avail" -lt "$floor_kb" ]; then
      pkill -x java
      pkill -x bazel
      if [ -z "$listed" ]; then
        listed=1
        echo "::error::/ has under $((floor_kb / 1048576))G free; stopping Bazel so the job can report"
        bases=("$HOME"/.bazel "$HOME"/.cache/bazel/_bazel_*/* /mnt/dx/output_base)
        caches=("$temp/dx-repository-cache" "$temp/dx-repo-contents" /mnt/dx/dx-repository-cache /mnt/dx/dx-repo-contents)
        for dir in "${caches[@]}" "${bases[@]/%//external}" "${bases[@]/%//execroot}" "${bases[@]/%//sandbox}"; do
          [ -d "$dir" ] && du -xsh "$dir" 2>/dev/null | sed 's/^/disk-watch:   /'
        done
        for base in "${bases[@]}"; do
          [ -d "$base/external" ] || continue
          du -xs "$base"/external/* "$base"/execroot/*/bazel-out/* 2>/dev/null | sort -n | tail -n 30 | sed 's/^/disk-watch: top /'
        done
      fi
    fi
  fi
  sleep "$interval"
done
