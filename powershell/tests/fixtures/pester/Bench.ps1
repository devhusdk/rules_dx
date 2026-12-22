Set-StrictMode -Version Latest
$ErrorActionPreference = 'Continue'
$pwsh = [Environment]::ProcessPath
$pester = (Get-Module -ListAvailable -Name Pester | ForEach-Object { "$($_.Version) $($_.Path)" }) -join "`n"
$main = $env:RULES_POWERSHELL_MAIN
$greeter = Join-Path $PSScriptRoot 'Greeter.Tests.ps1'
$root = Join-Path $env:TEST_TMPDIR 'bench'
[System.IO.Directory]::CreateDirectory($root) | Out-Null
$script = Join-Path $root 'bench.sh'
[System.IO.File]::WriteAllText($script, @'
export PATH=/usr/bin:/bin:/usr/sbin:/sbin
run() {
  label=$1; shift
  for i in $N; do
    h=$(mktemp -d "$ROOT/h.XXXX")
    /usr/bin/time -l env HOME="$h" USERPROFILE="$h" "$@" >"$ROOT/out" 2>"$ROOT/err"
    echo "$label $i $(grep -E ' real ' "$ROOT/err" | tr -s ' ') faults=$(grep 'page faults' "$ROOT/err" | awk '{print $1}') rss=$(grep 'maximum resident' "$ROOT/err" | awk '{print $1}') ctx=$(grep 'involuntary' "$ROOT/err" | awk '{print $1}') files=$(find "$h" -type f | wc -l | tr -d ' ')"
    rm -rf "$h"
  done
}
suite() {
  T=POWERSHELL_TELEMETRY_OPTOUT
  run "$1 true" /usr/bin/true
  run "$1 bare" "$PWSH" -NoProfile -Command 'exit 0'
  run "$1 bare-optout" $T=1 "$PWSH" -NoProfile -Command 'exit 0'
  run "$1 import" $T=1 "$PWSH" -NoProfile -Command 'Import-Module Pester -RequiredVersion 5.7.1'
  run "$1 miss" $T=1 "$PWSH" -NoProfile -Command 'Get-Command No-SuchCommand'
  run "$1 greeter" "$PWSH" -NoProfile -File "$GREETER"
  run "$1 greeter-optout" $T=1 "$PWSH" -NoProfile -File "$GREETER"
  run "$1 greeter-nopgo" $T=1 DOTNET_TieredPGO=0 "$PWSH" -NoProfile -File "$GREETER"
  run "$1 greeter-nowx" $T=1 DOTNET_TieredPGO=0 DOTNET_EnableWriteXorExecute=0 "$PWSH" -NoProfile -File "$GREETER"
  run "$1 greeter-nor2r" $T=1 DOTNET_ReadyToRun=0 "$PWSH" -NoProfile -File "$GREETER"
}
echo "== host"; uname -a; sysctl -n hw.ncpu hw.memsize machdep.cpu.brand_string machdep.cpu.leaf7_features; spctl --status
ls /usr/local/share/powershell/Modules | tr '\n' ' '; echo; find /usr/local/share/powershell/Modules -name '*.psd1' | wc -l
echo "== top"; ps -Ao pcpu,rss,comm -r | head -15
N="1 2 3"; suite quiet
echo "== copy: a first run of files the host has not seen"
cp -RL "$(dirname "$PWSH")" "$ROOT/pwsh"
ORIG=$PWSH; PWSH=$ROOT/pwsh/pwsh
run "copy bare" "$PWSH" -NoProfile -Command 'exit 0'
PWSH=$ORIG
echo "== load"
i=0; while [ $i -lt 40 ]; do (while :; do :; done) & i=$((i+1)); done
sleep 30; uptime
N=1; suite loaded
echo "== top"; ps -Ao pcpu,rss,comm -r | head -60 | awk '{print $1,$2,$3}' | sort | uniq -c | sort -rn | head -20
kill $(jobs -p)
'@)
"pwsh $pwsh"
"main $main"
"pester`n$pester"
"PSModulePath $env:PSModulePath"
$env:PWSH = $pwsh; $env:GREETER = $greeter; $env:ROOT = $root
& /bin/bash $script
exit 0
