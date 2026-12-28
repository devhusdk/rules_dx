using module Runfiles

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$runfiles = [Runfiles]::Create()
$script = $runfiles.Rlocation($env:DX_ANALYZER_SCRIPT)
$settings = $runfiles.Rlocation($env:DX_ANALYZER_SETTINGS)
$pwsh = (Get-Process -Id $PID).Path

$properties = (1..12 | ForEach-Object { "    [DxAbsentKey('k$_')]`n    [string]`$P$_`n" }) -join ''
$class = "class Probe : DxAbsentBase {`n$properties}`n"
$cases = @(
    @{ Name = 'base_class.psm1'; Text = $class; Rules = @() }
    @{ Name = 'using_module.psm1'; Text = "using module DxAbsent`n$class"; Rules = @() }
    @{ Name = 'base_class_and_alias.psm1'; Text = "${class}gci`n"; Rules = @('PSAvoidUsingCmdletAliases') }
)
$paths = @(foreach ($case in $cases) {
        $path = Join-Path $env:TEST_TMPDIR $case.Name
        [System.IO.File]::WriteAllText($path, $case.Text)
        $path
    })

function Invoke-Script {
    $output = (& $pwsh -NoProfile -NonInteractive -File $script @args | Out-String).Trim()
    if ($LASTEXITCODE -ne 0) {
        throw "exit ${LASTEXITCODE}: $output"
    }
    return , @(($output | ConvertFrom-Json).files)
}

$failures = [System.Collections.Generic.List[string]]::new()
$files = Invoke-Script --settings $settings @paths
for ($i = 0; $i -lt $cases.Count; $i++) {
    $want = $cases[$i].Rules -join ','
    $got = @($files[$i].diagnostics | ForEach-Object { $_.rule }) -join ','
    if ($got -ne $want) {
        $failures.Add("$($cases[$i].Name): want the rules '$want', got '$got'")
    }
}

$unformatted = Join-Path $env:TEST_TMPDIR 'unformatted.psm1'
[System.IO.File]::WriteAllText($unformatted, $class.Replace('    ', '  '))
$null = Invoke-Script --format-write $unformatted
$written = [System.IO.File]::ReadAllText($unformatted)
if ($written -ne $class) {
    $failures.Add("format: want '$class', got '$written'")
}
if ($failures.Count -gt 0) {
    [Console]::Error.WriteLine($failures -join "`n")
    exit 1
}
exit 0
