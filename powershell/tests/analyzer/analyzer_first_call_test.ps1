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

foreach ($case in $cases) {
    for ($run = 1; $run -le 15; $run++) {
        $output = (& $pwsh -NoProfile -NonInteractive -File $script --settings $settings $case.Path | Out-String).Trim()
        $code = $LASTEXITCODE
        $report = $output | ConvertFrom-Json
        if ($code -ne 0) {
            $failures.Add("$($case.Path) run ${run}: exit ${code}: $output")
            continue
        }
        $rules = @($report.files[0].diagnostics | ForEach-Object { $_.rule } | Sort-Object)
        if (($rules -join ',') -ne ($case.Rules -join ',')) {
            $failures.Add("$($case.Path) run ${run}: want the rules $($case.Rules -join ','), got $($rules -join ',')")
        }
    }
}

if ($failures.Count -gt 0) {
    [Console]::Error.WriteLine($failures -join "`n")
    exit 1
}
exit 0
