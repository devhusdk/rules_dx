using module Runfiles

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$runfiles = [Runfiles]::Create()
$script = $runfiles.Rlocation($env:DX_ANALYZER_SCRIPT)
$settings = $runfiles.Rlocation($env:DX_ANALYZER_SETTINGS)
$pwsh = (Get-Process -Id $PID).Path
$preamble = "Set-StrictMode -Version Latest`n`$ErrorActionPreference = 'Stop'`n"

$cases = @(
    @{ Name = 'late_preamble.ps1'; Text = "Write-Output 'a'`n$preamble"; Rules = @('guard/script_preamble') }
    @{ Name = 'weak_strict_mode.ps1'; Text = "Set-StrictMode -Version 1.0`n`$ErrorActionPreference = 'Stop'`n"; Rules = @('guard/script_preamble') }
    @{ Name = 'preference_continue.ps1'; Text = "Set-StrictMode -Version 3.0`n`$ErrorActionPreference = 'Continue'`n"; Rules = @('guard/script_preamble') }
    @{ Name = 'using_module.ps1'; Text = "using module DxAbsent`nWrite-Output 'a'`n"; Rules = @('guard/script_preamble') }
    @{ Name = 'preamble.ps1'; Text = "param([string]`$Name = 'a')`n${preamble}Write-Output `$Name`n"; Rules = @() }
    @{ Name = 'pester.ps1'; Text = "Describe 'a' {`n    It 'b' { 1 | Should -Be 1 }`n}`n"; Rules = @() }
    @{ Name = 'statement.psm1'; Text = "Write-Output 'a'`n"; Rules = @() }
    @{ Name = 'silenced.ps1'; Text = "${preamble}Get-Item -LiteralPath 'a' -ErrorAction:Ignore # Why: it may be absent`nGet-Item -LiteralPath 'b' -ErrorAction Ignore`n"; Rules = @('guard/silenced_error') }
    @{ Name = 'silenced_with_reason.ps1'; Text = "$preamble# Why: it may be absent`nGet-Item -LiteralPath 'a' -ErrorAction SilentlyContinue`n"; Rules = @() }
    @{ Name = 'blank_reason.psm1'; Text = "[Diagnostics.CodeAnalysis.SuppressMessageAttribute('PSShouldProcess', '', Justification = ' ')]`nparam()`n"; Rules = @('guard/reasonless_suppression') }
    @{ Name = 'reason.psm1'; Text = "[Diagnostics.CodeAnalysis.SuppressMessageAttribute('PSShouldProcess', '', Justification = 'read only')]`nparam()`n"; Rules = @() }
)
$paths = @(foreach ($case in $cases) {
        $path = Join-Path $env:TEST_TMPDIR $case.Name
        [System.IO.File]::WriteAllText($path, $case.Text)
        $path
    })
$output = (& $pwsh -NoProfile -NonInteractive -File $script --settings $settings @paths | Out-String).Trim()
if ($LASTEXITCODE -ne 0) {
    throw "exit ${LASTEXITCODE}: $output"
}
$files = @(($output | ConvertFrom-Json).files)

$failures = [System.Collections.Generic.List[string]]::new()
for ($i = 0; $i -lt $cases.Count; $i++) {
    $want = $cases[$i].Rules -join ','
    $got = @($files[$i].diagnostics | ForEach-Object { $_.rule } | Where-Object { $_ -like 'guard/*' }) -join ','
    if ($got -ne $want) {
        $failures.Add("$($cases[$i].Name): want the rules '$want', got '$got'")
    }
}
if ($failures.Count -gt 0) {
    [Console]::Error.WriteLine($failures -join "`n")
    exit 1
}
exit 0
