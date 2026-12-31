#!/usr/bin/env bash
uname -a
ps1=$(cygpath -w "$PWD/tools/ci/processes.ps1")
sys=$(cygpath -S)
for i in 1 2 3; do
  time timeout 100 "$sys/WindowsPowerShell/v1.0/powershell.exe" -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "$ps1" </dev/null | head -2
done
time timeout 100 "$sys/WindowsPowerShell/v1.0/powershell.exe" -NoProfile -NonInteractive -Command 1
time timeout 100 pwsh -NoProfile -NonInteractive -File "$ps1" | head -2
time timeout 100 tasklist | head -5
export DX_DISK_WATCH_PATHS=/d/a DX_DISK_WATCH_FLOOR_GB=0 DX_DISK_WATCH_MEM_FLOOR_MB=1000000000 DX_DISK_WATCH_MEM_STOP_MB=0
for poll in 0 0 0 1; do
  export DX_DISK_WATCH_POLL_SECONDS=$poll
  PS4='+$(date +%T.%N) $BASHPID $LINENO ' timeout 120 bash -x tools/ci/disk_watch.sh sleep 40 >"/tmp/w$poll" 2>&1
  echo "poll $poll rc $?"
  wc -l "/tmp/w$poll"
  head -c 9000 "/tmp/w$poll"
  echo; echo ......
  tail -c 5000 "/tmp/w$poll"
done
true
