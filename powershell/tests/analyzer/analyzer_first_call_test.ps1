using module Runfiles

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$runfiles = [Runfiles]::Create()
$script = $runfiles.Rlocation($env:DX_ANALYZER_SCRIPT)
$settings = $runfiles.Rlocation($env:DX_ANALYZER_SETTINGS)
$fixture = $runfiles.Rlocation($env:DX_ANALYZER_FIXTURE)
$pwsh = (Get-Process -Id $PID).Path
$failures = [System.Collections.Generic.List[string]]::new()

# The race hits the first analysis of a process about one run in three, so every run is a new process.
for ($run = 1; $run -le 15; $run++) {
    $output = (& $pwsh -NoProfile -NonInteractive -File $script --settings $settings $fixture | Out-String).Trim()
    $report = $output | ConvertFrom-Json
    if ($report.PSObject.Properties.Name -contains 'error') {
        $failures.Add("run ${run}: $($report.error)")
    }
}

if ($failures.Count -gt 0) {
    [Console]::Error.WriteLine($failures -join "`n")
    exit 1
}
exit 0
