#!/usr/bin/env bash
set -euo pipefail
read -ra roots <<< "${DX_DISK_WATCH_PATHS-}"
if [[ ${#roots[@]} -eq 0 ]]; then
  exec "$@"
fi
every=${DX_DISK_WATCH_SECONDS:-300}
poll=${DX_DISK_WATCH_POLL_SECONDS:-15}
floor_gb=${DX_DISK_WATCH_FLOOR_GB:-3}
meminfo=${DX_DISK_WATCH_MEMINFO:-/proc/meminfo}
found=()

existing() {
  local root
  found=()
  for root in "${roots[@]}"; do
    if [[ -e ${root} ]]; then
      found+=("${root}")
    fi
  done
}

report() {
  local now
  existing
  now=$(date -u +%H:%M:%S)
  echo "disk watch ${now}: $1"
  df -h / ${found[@]+"${found[@]}"} | awk '!seen[$0]++'
  if [[ -r ${meminfo} ]]; then
    awk '/^(MemTotal|MemAvailable|SwapTotal|SwapFree):/ { line = line sprintf(" %s %d MB", $1, $2 / 1024) } END { print "memory:" line }' "${meminfo}"
  fi
}

watch() {
  local last=${SECONDS} nap="" free_kb
  trap 'kill "${nap}" 2> /dev/null; exit 0' TERM
  while true; do
    sleep "${poll}" &
    nap=$!
    wait "${nap}"
    existing
    free_kb=$(df --output=avail -k / ${found[@]+"${found[@]}"} | awk 'NR > 1 && (min == "" || $1 < min) { min = $1 } END { print min }')
    if ((free_kb < floor_gb * 1024 * 1024)); then
      report "less than ${floor_gb} GB free, stopping the command so the runner can still write its log"
      echo "::error::less than ${floor_gb} GB of disk left; see the disk watch lines for what grew"
      kill -TERM -- "-$1" 2> /dev/null || true
      if [[ ${#found[@]} -gt 0 ]]; then
        du -xsh "${found[@]}" 2> /dev/null || true
      fi
      return
    fi
    if ((SECONDS - last >= every)); then
      report "every ${every}s"
      last=${SECONDS}
    fi
  done
}

report "start"
set -m
"$@" &
command_pid=$!
set +m
trap 'kill -INT -- "-${command_pid}" 2> /dev/null || true' INT
trap 'kill -TERM -- "-${command_pid}" 2> /dev/null || true' TERM
watch "${command_pid}" &
watch_pid=$!
code=0
while true; do
  wait "${command_pid}" && code=0 || code=$?
  if ! kill -0 "${command_pid}" 2> /dev/null; then
    break
  fi
done
kill "${watch_pid}" 2> /dev/null || true
wait "${watch_pid}" 2> /dev/null || true
report "end, exit ${code}"
exit "${code}"
