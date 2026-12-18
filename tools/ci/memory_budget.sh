#!/usr/bin/env bash
set -euo pipefail
reserve_mb=1536
if [[ "${RUNNER_OS:?}" == macOS ]]; then
  total_mb=$(( $(sysctl -n hw.memsize) >> 20 ))
else
  total_mb=$(( $(awk '/^MemTotal:/ { print $2 }' "${DX_MEMINFO:-/proc/meminfo}") >> 10 ))
fi
case "${RUNNER_OS}/${RUNNER_ARCH:-}" in
  macOS/ARM64) spawn_pct=20 cap_mb=4096 ;;
  macOS/*) spawn_pct=25 cap_mb=$(( total_mb * 3 / 4 )) ;;
  Linux/*) spawn_pct=33 cap_mb=$(( total_mb / 2 )) ;;
  *) spawn_pct=33 cap_mb=$(( total_mb * 3 / 4 )) ;;
esac
spawn_mb=$(( total_mb * spawn_pct / 100 ))
heap_mb=$(( total_mb - spawn_mb - reserve_mb ))
if (( heap_mb > cap_mb )); then
  heap_mb=${cap_mb}
fi
echo "${RUNNER_OS} ${RUNNER_ARCH:-}: ${total_mb} MB RAM, ${spawn_mb} MB for local actions, ${heap_mb} MB Bazel heap, ${reserve_mb} MB left for the rest"
{
  if [[ "${RUNNER_OS}/${RUNNER_ARCH:-}" == macOS/ARM64 ]]; then
    echo "common --notrack_incremental_state"
    echo "cquery --track_incremental_state"
    echo "aquery --track_incremental_state"
    echo "startup --host_jvm_args=-XX:+UseCompactObjectHeaders"
  fi
  if [[ "${RUNNER_OS}" == Linux || "${RUNNER_OS}" == macOS ]]; then
    echo "startup --host_jvm_args=-XX:+UseParallelGC"
  fi
  echo "common --local_resources=memory=${spawn_mb}"
} >> user.bazelrc
{
  echo "DX_BAZEL_HEAP=${heap_mb}m"
  if [[ "${RUNNER_OS}/${RUNNER_ARCH:-}" == macOS/ARM64 ]]; then
    echo "DX_NESTED_BAZEL_HEAP=1g"
  fi
} >> "${GITHUB_ENV:?}"
