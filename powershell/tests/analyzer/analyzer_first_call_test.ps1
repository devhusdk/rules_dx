using module Runfiles

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$runfiles = [Runfiles]::Create()
$script = $runfiles.Rlocation($env:DX_ANALYZER_SCRIPT)
$settings = $runfiles.Rlocation($env:DX_ANALYZER_SETTINGS)
$fixture = $runfiles.Rlocation($env:DX_ANALYZER_FIXTURE)
$pwsh = (Get-Process -Id $PID).Path
$exporting = Join-Path $env:TEST_TMPDIR 'exporting.psm1'
Set-Content -LiteralPath $exporting -Value @'
function Get-Pro#be {
    [CmdletBinding()]
    param()
}
Export-ModuleMember -Function Get-Pro#be
'@

$cases = @(
    @{ Path = $fixture; Rules = @() },
    @{ Path = $exporting; Rules = @('PSProvideCommentHelp', 'PSReservedCmdletChar') }
)
$failures = [System.Collections.Generic.List[string]]::new()

$runs = foreach ($case in $cases) {
    for ($run = 1; $run -le 15; $run++) {
        @{ Path = $case.Path; Rules = $case.Rules; Run = $run }
    }
}
$results = @($runs | ForEach-Object -ThrottleLimit 4 -Parallel {
        $output = & $using:pwsh -NoProfile -NonInteractive -File $using:script --settings $using:settings $_.Path
        @{ Case = $_; Code = $LASTEXITCODE; Output = ($output -join "`n").Trim() }
    })
if ($results.Count -ne $runs.Count) {
    $failures.Add("want $($runs.Count) analyzer runs, got $($results.Count)")
}

foreach ($result in $results) {
    $case = $result.Case
    $name = "$($case.Path) run $($case.Run)"
    if ($result.Code -ne 0) {
        $failures.Add("${name}: exit $($result.Code): $($result.Output)")
        continue
    }
    $report = $result.Output | ConvertFrom-Json
    $rules = @($report.files[0].diagnostics | ForEach-Object { $_.rule } | Sort-Object)
    if (($rules -join ',') -ne ($case.Rules -join ',')) {
        $failures.Add("${name}: want the rules $($case.Rules -join ','), got $($rules -join ',')")
    }
}

if ($failures.Count -gt 0) {
    [Console]::Error.WriteLine($failures -join "`n")
    exit 1
}
exit 0
