#!/usr/bin/env bash
set -euo pipefail
read -ra roots <<<"${DX_DISK_WATCH_PATHS-}"
if [[ ${#roots[@]} -eq 0 ]]; then
  exec "$@"
fi
every=${DX_DISK_WATCH_SECONDS:-300}
poll=${DX_DISK_WATCH_POLL_SECONDS:-15}
floor_gb=${DX_DISK_WATCH_FLOOR_GB:-3}
low_gb=${DX_DISK_WATCH_LOW_GB:-40}
meminfo=${DX_DISK_WATCH_MEMINFO:-/proc/meminfo}
mem_floor_mb=${DX_DISK_WATCH_MEM_FLOOR_MB:-1536}
mem_stop_mb=${DX_DISK_WATCH_MEM_STOP_MB:-640}
swap_stop_mb=${DX_DISK_WATCH_SWAP_STOP_MB:-64}
pressure=${DX_DISK_WATCH_PRESSURE:-/proc/pressure}
proc_root=${DX_DISK_WATCH_PROC:-/proc}
ticks=${DX_DISK_WATCH_TICKS-}
found=()
processes=(ps -Ao "rss=,pid=,args=")
if command -v cygpath >/dev/null; then
  system=$(cygpath -S)
  script=$(cygpath -w "${BASH_SOURCE[0]%/*}/processes.ps1")
  processes=("${system}/WindowsPowerShell/v1.0/powershell.exe" -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "${script}")
fi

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
    awk '/^(MemTotal|MemFree|MemAvailable|SwapTotal|SwapFree):/ { line = line sprintf(" %s %d MB", $1, $2 / 1024) } END { print "memory:" line }' "${meminfo}"
  fi
}

free_kb() {
  existing
  df --output=avail -k / ${found[@]+"${found[@]}"} | awk 'NR > 1 && (min == "" || $1 < min) { min = $1 } END { print min }'
}

list_large() {
  local kb path root
  while IFS=$'\t' read -r kb path; do
    if ((kb >= 1024 * 1024)); then
      printf '%dG\t%s\n' "$((kb / 1024 / 1024))" "${path}"
      continue
    fi
    for root in "${found[@]}"; do
      if [[ ${path} == "${root}" ]]; then
        printf '%dM\t%s\n' "$((kb / 1024))" "${path}"
      fi
    done
  done
}

sizes() {
  existing
  if [[ ${#found[@]} -gt 0 ]]; then
    { timeout 600 du -xk --max-depth=1 "${found[@]}" 2>/dev/null || true; } | list_large
  fi
}

low_memory() {
  local kind now rows rss pid args cwd
  now=$(date -u +%H:%M:%S)
  echo "disk watch ${now}: less than ${mem_floor_mb} MB of memory available"
  awk '/^(MemFree|MemAvailable|SwapFree|Dirty|Writeback):/ { line = line sprintf(" %s %d MB", $1, $2 / 1024) } END { print "memory:" line }' "${meminfo}"
  for kind in memory io cpu; do
    if [[ -r ${pressure}/${kind} ]]; then
      awk -v kind="${kind}" '{ print "pressure " kind ": " $0 }' "${pressure}/${kind}"
    fi
  done
  echo "largest processes (MB, pid, cwd, command):"
  if ! rows=$("${processes[@]}" | tr -d '\r' | sort -rn | awk 'NR <= 8'); then
    echo "could not list processes"
    return
  fi
  while read -r rss pid args; do
    cwd=$(readlink "${proc_root}/${pid}/cwd" 2>/dev/null) || cwd="?"
    printf '%6d %s %s %s\n' "$((rss / 1024))" "${pid}" "${cwd}" "${args:0:160}"
  done <<<"${rows}"
}

nap_once() {
  if [[ -n ${ticks} ]]; then
    read -r _ <"${ticks}/tick"
  else
    exec sleep "${poll}"
  fi
}

memory_mb() {
  if [[ -r ${meminfo} ]]; then
    awk '{ mb[$1] = int($2 / 1024) } END { print ("MemAvailable:" in mb) ? mb["MemAvailable:"] : mb["MemFree:"], mb["SwapFree:"] + 0 }' "${meminfo}"
  fi
}

stop() {
  trap '' TERM
  date -u "+PROBE stop %H:%M:%S.%N"
  if [[ -n ${DX_PROBE_TASKKILL-} ]]; then
    local winpid
    winpid=$(cat "/proc/$1/winpid")
    MSYS2_ARG_CONV_EXCL="*" taskkill /T /F /PID "${winpid}" 2>&1 || true
  else
    kill -TERM -- "-$1" 2>/dev/null || true
  fi
  date -u "+PROBE stopped %H:%M:%S.%N"
}

watch() {
  local last=${SECONDS} free memory avail_mb swap_mb low_at="" exhausted=0
  trap 'kill "$!" 2> /dev/null; exit 0' TERM
  while true; do
    nap_once &
    wait "$!"
    free=$(free_kb)
    if ((free < floor_gb * 1024 * 1024)); then
      report "less than ${floor_gb} GB free, stopping the command so the runner can still write its log"
      echo "::error::less than ${floor_gb} GB of disk left; see the disk watch lines for what grew"
      stop "$1"
      sizes
      return
    fi
    memory=$(memory_mb)
    read -r avail_mb swap_mb <<<"${memory}"
    if [[ -n ${avail_mb} ]] && ((avail_mb < mem_stop_mb && swap_mb < swap_stop_mb)); then
      exhausted=$((exhausted + 1))
    else
      exhausted=0
    fi
    if ((exhausted == 2)); then
      echo "::error::less than ${mem_stop_mb} MB of memory and no swap left, stopping the command so the runner can still write its log; see the disk watch lines for the largest processes"
      stop "$1"
      return
    fi
    if [[ -n ${avail_mb} ]] && ((avail_mb < mem_floor_mb)) && [[ -z ${low_at} || $((SECONDS - low_at)) -ge 60 ]]; then
      low_memory
      low_at=${SECONDS}
    fi
    if ((SECONDS - last >= every)); then
      report "every ${every}s"
      last=${SECONDS}
    fi
    if [[ -n ${ticks} ]]; then
      echo polled >"${ticks}/ack"
    fi
  done
}

command_pid=
missed=
forward() {
  if [[ -n ${command_pid} ]]; then
    kill "-$1" -- "-${command_pid}" 2>/dev/null || true
  else
    missed=$1
  fi
}

trap 'forward INT' INT
trap 'forward TERM' TERM
report "start"
set -m
"$@" &
command_pid=$!
set +m
if [[ -n ${missed} ]]; then
  forward "${missed}"
fi
watch "${command_pid}" &
watch_pid=$!
code=0
while true; do
  wait "${command_pid}" && code=0 || code=$?
  if ! kill -0 "${command_pid}" 2>/dev/null; then
    break
  fi
done
kill "${watch_pid}" 2>/dev/null || true
wait "${watch_pid}" 2>/dev/null || true
report "end, exit ${code}"
free=$(free_kb)
if ((free < low_gb * 1024 * 1024)); then
  sizes
fi
exit "${code}"
