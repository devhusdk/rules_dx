using module Runfiles

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$runfiles = [Runfiles]::Create()
$script = $runfiles.Rlocation($env:DX_ANALYZER_SCRIPT)
$fixture = $runfiles.Rlocation($env:DX_ANALYZER_FIXTURE)
$pwsh = (Get-Process -Id $PID).Path
$settings = Join-Path $env:TEST_TMPDIR 'unknown_rule.psd1'
Set-Content -LiteralPath $settings -Value "@{ IncludeRules = @('PSNoSuchRule') }"

$output = (& $pwsh -NoProfile -NonInteractive -File $script --settings $settings $fixture | Out-String).Trim()
$code = $LASTEXITCODE
$report = $output | ConvertFrom-Json
if ($code -ne 70 -or $report.error -ne 'IncludeRules names the unknown rule PSNoSuchRule') {
    [Console]::Error.WriteLine("want exit 70 and the analyzer error, got exit ${code}: $output")
    exit 1
}
exit 0
