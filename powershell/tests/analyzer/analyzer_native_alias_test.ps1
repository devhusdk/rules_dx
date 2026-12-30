using module Runfiles

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$runfiles = [Runfiles]::Create()
$script = $runfiles.Rlocation($env:DX_ANALYZER_SCRIPT)
$settings = $runfiles.Rlocation($env:DX_ANALYZER_SETTINGS)
$pwsh = (Get-Process -Id $PID).Path
$fixture = Join-Path $env:TEST_TMPDIR 'alias.ps1'
Set-Content -LiteralPath $fixture -Value @'
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

md -Path out -force
'@

$output = (& $pwsh -NoProfile -NonInteractive -File $script --settings $settings $fixture | Out-String).Trim()
if ($LASTEXITCODE -ne 0) {
    throw "exit ${LASTEXITCODE}: $output"
}
$diagnostics = @(@(($output | ConvertFrom-Json).files)[0].diagnostics)
$casing = @($diagnostics | Where-Object { $_.rule -eq 'PSUseCorrectCasing' } | ForEach-Object { $_.message })
if ($casing.Count -ne 1 -or $casing[0] -cnotmatch "'Force'") {
    throw "want one casing finding for -force, got: $output"
}
exit 0
