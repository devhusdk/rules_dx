#!/usr/bin/env bash
set -x
cat /proc/meminfo
uname -a
time df --output=avail -k / D: /d
time df -h / D:/ 
ps -Ao rss=,pid=,args= | head -3
time pwsh -NoProfile -Command 'Get-CimInstance Win32_OperatingSystem | Format-List TotalVisibleMemorySize,FreePhysicalMemory,TotalVirtualMemorySize,FreeVirtualMemory,SizeStoredInPagingFiles,FreeSpaceInPagingFiles; Get-CimInstance Win32_PageFileUsage | Format-List *; Get-CimInstance Win32_PageFileSetting | Format-List *; Get-CimInstance Win32_ComputerSystem | Format-List AutomaticManagedPagefile,NumberOfLogicalProcessors; Get-Volume | Format-Table'
time pwsh -NoProfile -Command 'Get-CimInstance Win32_Process | Sort-Object PageFileUsage -Descending | Select-Object -First 8 | ForEach-Object { "{0} {1} {2} {3}" -f [int]($_.PageFileUsage/1KB), [int]($_.WorkingSetSize/1MB), $_.ProcessId, $_.CommandLine }'
set -m
bash -c 'ping -n 60 127.0.0.1 > /dev/null' &
p=$!
sleep 2; kill -TERM -- -$p; echo kill $?; wait $p; echo rc $?
tasklist | grep -i ping
true
