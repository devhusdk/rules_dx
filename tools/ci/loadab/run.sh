#!/usr/bin/env bash
set -uo pipefail
read -ra flags <<< "--lockfile_mode=error --//config:cross_tests $BAZEL_CONFIG ${BB_ARGS-}"
out="$RUNNER_TEMP/ab"
root="$RUNNER_TEMP/loadab"
if [[ -w /mnt/dx ]]; then root=/mnt/dx/loadab; fi
bazel shutdown
mkdir -p "$out" "$root"
one() {
  local arm=$1 threads=$2 name=$3 ob="$root/$3"
  local bin="$RUNNER_TEMP/bins/$arm" start end status
  start=$(date +%s.%N)
  "$bin" --output_base="$ob" build --noshow_progress "${flags[@]}" --loading_phase_threads="$threads" \
    --profile="$out/$name.profile.gz" --nobuild //... > "$out/$name.log" 2>&1
  status=$?
  end=$(date +%s.%N)
  heap=$("$bin" --output_base="$ob" info "${flags[@]}" used-heap-size-after-gc 2>/dev/null)
  "$bin" --output_base="$ob" shutdown
  rm -rf "$ob" 2>/dev/null || sudo rm -rf "$ob"
  echo "$name exit $status wall $(echo "$end - $start" | bc) heap $heap" | tee -a "$out/times.txt"
}
arms=("base 32" "base 128" "fix 32" "fix 128")
for a in "${arms[@]}"; do set -- $a; one "$1" "$2" "warm-$1-$2"; done
for round in 1 2 3 4; do
  for i in 0 1 2 3; do
    set -- ${arms[$(( (i + round) % 4 ))]}
    one "$1" "$2" "$round-$1-$2"
  done
done
