$os = Get-CimInstance Win32_OperatingSystem
'phys free {0} MB, commit free {1} of {2} MB' -f [int]($os.FreePhysicalMemory/1024), [int]($os.FreeVirtualMemory/1024), [int]($os.TotalVirtualMemorySize/1024)
Get-CimInstance Win32_PageFileUsage | ForEach-Object { 'pagefile {0} {1}/{2} MB' -f $_.Name, $_.CurrentUsage, $_.AllocatedBaseSize }
Get-CimInstance Win32_PageFileSetting | ForEach-Object { 'setting {0} {1}-{2}' -f $_.Name, $_.InitialSize, $_.MaximumSize }
'auto {0} procs {1}' -f (Get-CimInstance Win32_ComputerSystem).AutomaticManagedPagefile, (Get-Process).Count
Get-Process | Sort-Object PagedMemorySize64 -Descending | Select-Object -First 5 | ForEach-Object { '  {0} {1} MB handles {2}' -f $_.ProcessName, [int]($_.PagedMemorySize64/1MB), $_.HandleCount }
