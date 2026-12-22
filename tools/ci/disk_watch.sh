#!/usr/bin/env bash
set -euo pipefail

dump_threads() {
  local base pid file="${DX_PROFILE_DIR-}/bazel-threads-$1.txt"
  if ! {
    base=$(< "${RUNNER_TEMP-}/dx-output-base") &&
      pid=$(< "${base%$'\r'}/server/server.pid.txt") &&
      mkdir -p "${file%/*}" &&
      timeout 120 "${JAVA_HOME-}/bin/jcmd" "${pid%$'\r'}" Thread.dump_to_file "${file}" < /dev/null 2>&1
  }; then
    echo "disk watch: thread dump $1 failed"
  fi
}

watch_queue() {
  local queue_high=2 samples_high=3 samples_between=12 dumps_most=3
  local line stamp queue idle defender busy high=0 pause=0 dumps=0
  while IFS= read -r line; do
    line=${line//[$'\r"']/}
    if [[ ! ${line} =~ ^[0-9/]+\ [0-9:.]+, ]]; then
      if [[ -n ${line} && ${line} != "(PDH-CSV"* ]]; then
        echo "disk watch: typeperf: ${line}"
      fi
      continue
    fi
    IFS=, read -r stamp queue idle defender <<< "${line}"
    busy="?"
    if [[ ${idle} =~ ^[0-9]+ ]]; then
      busy=$((100 - BASH_REMATCH[0]))
    fi
    echo "disk watch ${stamp}: disk queue ${queue}, disk busy ${busy}%, MsMpEng CPU ${defender:-?}%"
    if [[ ${queue} =~ ^[0-9]+ ]] && ((BASH_REMATCH[0] >= queue_high)); then
      high=$((high + 1))
    else
      high=0
    fi
    if ((pause > 0)); then
      pause=$((pause - 1))
    elif ((high >= samples_high && dumps < dumps_most)); then
      dumps=$((dumps + 1))
      pause=${samples_between}
      echo "disk watch ${stamp}: the disk queue stayed high, writing thread dump ${dumps}"
      dump_threads "${dumps}"
    fi
  done
}

watch_windows() {
  local samples typeperf_pid watch_pid code=0
  exec {samples}< <(exec typeperf -si 15 '\PhysicalDisk(_Total)\Current Disk Queue Length' '\PhysicalDisk(_Total)\% Idle Time' '\Process(MsMpEng)\% Processor Time' < /dev/null || true)
  typeperf_pid=$!
  watch_queue <&"${samples}" &
  watch_pid=$!
  exec {samples}<&-
  "$@" || code=$?
  kill "${typeperf_pid}" 2> /dev/null || true
  wait "${watch_pid}" || true
  exit "${code}"
}

if [[ ${RUNNER_OS-} == Windows ]]; then
  watch_windows "$@"
fi
read -ra roots <<< "${DX_DISK_WATCH_PATHS-}"
if [[ ${#roots[@]} -eq 0 ]]; then
  exec "$@"
fi
every=${DX_DISK_WATCH_SECONDS:-300}
poll=${DX_DISK_WATCH_POLL_SECONDS:-15}
floor_gb=${DX_DISK_WATCH_FLOOR_GB:-3}
meminfo=${DX_DISK_WATCH_MEMINFO:-/proc/meminfo}
mem_floor_mb=${DX_DISK_WATCH_MEM_FLOOR_MB:-1536}
pressure=${DX_DISK_WATCH_PRESSURE:-/proc/pressure}
proc_root=${DX_DISK_WATCH_PROC:-/proc}
ticks=${DX_DISK_WATCH_TICKS-}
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

low_memory() {
  local kind now rows rss pid args cwd
  now=$(date -u +%H:%M:%S)
  echo "disk watch ${now}: less than ${mem_floor_mb} MB of memory available"
  awk '/^(MemAvailable|SwapFree|Dirty|Writeback):/ { line = line sprintf(" %s %d MB", $1, $2 / 1024) } END { print "memory:" line }' "${meminfo}"
  for kind in memory io cpu; do
    if [[ -r ${pressure}/${kind} ]]; then
      awk -v kind="${kind}" '{ print "pressure " kind ": " $0 }' "${pressure}/${kind}"
    fi
  done
  echo "largest processes (RSS MB, pid, cwd, command):"
  if ! rows=$(ps -Ao rss=,pid=,args= | sort -rn | awk 'NR <= 8'); then
    echo "ps failed"
    return
  fi
  while read -r rss pid args; do
    cwd=$(readlink "${proc_root}/${pid}/cwd" 2> /dev/null) || cwd="?"
    printf '%6d %s %s %s\n' "$((rss / 1024))" "${pid}" "${cwd}" "${args:0:160}"
  done <<< "${rows}"
}

nap_once() {
  if [[ -n ${ticks} ]]; then
    read -r _ < "${ticks}/tick"
  else
    exec sleep "${poll}"
  fi
}

available_mb() {
  if [[ -r ${meminfo} ]]; then
    awk '/^MemAvailable:/ { print int($2 / 1024) }' "${meminfo}"
  fi
}

watch() {
  local last=${SECONDS} nap="" free_kb avail_mb low_at=""
  trap 'kill "${nap}" 2> /dev/null; exit 0' TERM
  while true; do
    nap_once &
    nap=$!
    wait "${nap}"
    existing
    free_kb=$(df --output=avail -k / ${found[@]+"${found[@]}"} | awk 'NR > 1 && (min == "" || $1 < min) { min = $1 } END { print min }')
    if ((free_kb < floor_gb * 1024 * 1024)); then
      report "less than ${floor_gb} GB free, stopping the command so the runner can still write its log"
      echo "::error::less than ${floor_gb} GB of disk left; see the disk watch lines for what grew"
      trap '' TERM
      kill -TERM -- "-$1" 2> /dev/null || true
      if [[ ${#found[@]} -gt 0 ]]; then
        timeout 30 du -xsh "${found[@]}" 2> /dev/null || true
      fi
      return
    fi
    avail_mb=$(available_mb)
    if [[ -n ${avail_mb} ]] && ((avail_mb < mem_floor_mb)) && [[ -z ${low_at} || $((SECONDS - low_at)) -ge 60 ]]; then
      low_memory
      low_at=${SECONDS}
    fi
    if ((SECONDS - last >= every)); then
      report "every ${every}s"
      last=${SECONDS}
    fi
    if [[ -n ${ticks} ]]; then
      echo polled > "${ticks}/ack"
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
