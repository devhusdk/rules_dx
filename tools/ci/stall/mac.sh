#!/usr/bin/env bash
set -uo pipefail
out="$RUNNER_TEMP/stall"
mkdir -p "$out/dumps"
jdk=$JAVA_HOME
unset JAVA_HOME
PATH=$(tr : "\n" <<< "$PATH" | grep -vxF "$jdk/bin" | paste -sd :)
sample() {
  local n=0 pid recording=
  while true; do
    pid=$("$jdk/bin/jcmd" -l 2>/dev/null | awk '/A-server|BazelServer/ && !/jcmd/ {print $1; exit}')
    if [[ -n $pid ]]; then
      if [[ $recording != "$pid" ]]; then
        "$jdk/bin/jcmd" "$pid" JFR.start name=stall settings=profile "filename=$out/server-$pid.jfr" >> "$out/dumps/jcmd.log" 2>&1
        recording=$pid
      fi
      timeout 60 "$jdk/bin/jcmd" "$pid" Thread.print > "$out/dumps/$(date +%s)-print.txt" 2>&1
      ((n % 4)) || timeout 90 "$jdk/bin/jcmd" "$pid" JFR.dump name=stall "filename=$out/server-$pid.jfr" >> "$out/dumps/jcmd.log" 2>&1
      n=$((n + 1))
    fi
    sleep 15
  done
}
sample &
sampler=$!
tools/ci/disk_watch.sh tools/ci/check.sh
status=$?
pid=$("$jdk/bin/jcmd" -l 2>/dev/null | awk '/A-server|BazelServer/ && !/jcmd/ {print $1; exit}')
if [[ -n $pid ]]; then
  timeout 120 "$jdk/bin/jcmd" "$pid" JFR.dump name=stall "filename=$out/server-$pid.jfr" >> "$out/dumps/jcmd.log" 2>&1
fi
kill "$sampler"
echo "check exit $status" | tee "$out/status.txt"
exit 0
