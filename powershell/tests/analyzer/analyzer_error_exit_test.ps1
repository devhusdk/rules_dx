using module Runfiles

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$runfiles = [Runfiles]::Create()
$script = $runfiles.Rlocation($env:DX_ANALYZER_SCRIPT)
$fixture = $runfiles.Rlocation($env:DX_ANALYZER_FIXTURE)
$pwsh = (Get-Process -Id $PID).Path
$settings = Join-Path $env:TEST_TMPDIR 'unknown_rule.psd1'
Set-Content -LiteralPath $settings -Value "@{ IncludeRules = @('PSNoSuchRule') }"
$missing = Join-Path $env:TEST_TMPDIR 'missing.ps1'

$cases = @(
    @{ Arguments = @('--settings', $settings, $fixture); Error = 'IncludeRules names the unknown rule PSNoSuchRule' },
    @{ Arguments = @('--format-check', $missing); Error = "*'$missing'*" }
)
$failed = $false
foreach ($case in $cases) {
    $arguments = $case.Arguments
    $output = (& $pwsh -NoProfile -NonInteractive -File $script @arguments | Out-String).Trim()
    $code = $LASTEXITCODE
    $report = $output | ConvertFrom-Json
    if ($code -ne 70 -or $report.error -notlike $case.Error) {
        [Console]::Error.WriteLine("$($arguments -join ' '): want exit 70 and an error like $($case.Error), got exit ${code}: $output")
        $failed = $true
    }
}
if ($failed) {
    exit 1
}
exit 0
