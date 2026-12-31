Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
Get-CimInstance Win32_Process | ForEach-Object {
    $command = if ($_.CommandLine) { $_.CommandLine } else { $_.Name }
    '{0} {1} {2}' -f $_.PageFileUsage, $_.ProcessId, ($command -replace '\s+', ' ')
}
