Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
([wmisearcher]'SELECT CommandLine, Name, PageFileUsage, ProcessId FROM Win32_Process').Get() | ForEach-Object {
    $command = if ($_.CommandLine) { $_.CommandLine } else { $_.Name }
    '{0} {1} {2}' -f $_.PageFileUsage, $_.ProcessId, ($command -replace '\s+', ' ')
}
