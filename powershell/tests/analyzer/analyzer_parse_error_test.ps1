using module Runfiles

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$runfiles = [Runfiles]::Create()
$script = $runfiles.Rlocation($env:DX_ANALYZER_SCRIPT)
$settings = $runfiles.Rlocation($env:DX_ANALYZER_SETTINGS)
$pwsh = (Get-Process -Id $PID).Path
$broken = Join-Path $env:TEST_TMPDIR 'broken.ps1'
Set-Content -LiteralPath $broken -Value 'function Get-Probe {'

$output = (& $pwsh -NoProfile -NonInteractive -File $script --settings $settings $broken | Out-String).Trim()
$code = $LASTEXITCODE
$report = $output | ConvertFrom-Json
$errors = @()
if ($code -eq 0) {
    $errors = @($report.files[0].diagnostics | Where-Object { $_.severity -eq 'ParseError' })
}
if ($errors.Count -ne 1) {
    [Console]::Error.WriteLine("want one parse error for one missing brace, got exit ${code}: $output")
    exit 1
}
exit 0
