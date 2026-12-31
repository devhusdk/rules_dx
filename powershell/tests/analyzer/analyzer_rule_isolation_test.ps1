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
$noisy = Join-Path $env:TEST_TMPDIR 'noisy.ps1'
Set-Content -LiteralPath $noisy -Value @'
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
Write-Host 'x'
gci
'@
$oneExcluded = Join-Path $env:TEST_TMPDIR 'one.psd1'
Set-Content -LiteralPath $oneExcluded -Value "@{ ExcludeRules = @('PSAvoidUsingWriteHost') }"
$twoExcluded = Join-Path $env:TEST_TMPDIR 'two.psd1'
Set-Content -LiteralPath $twoExcluded -Value "@{ ExcludeRules = @('PSAvoidUsingWriteHost', 'PSAvoidUsingCmdletAliases') }"
$recorder = Join-Path $env:TEST_TMPDIR 'record.ps1'
Set-Content -LiteralPath $recorder -Value @'
function global:Invoke-ScriptAnalyzer {
    param([string]$Path, [hashtable]$Settings)
    $call = @{ Path = $Path; Include = @($Settings['IncludeRules']); Exclude = @($Settings['ExcludeRules']) }
    [System.IO.File]::AppendAllText($env:DX_CALLS, (ConvertTo-Json -InputObject $call -Compress) + "`n")
    PSScriptAnalyzer\Invoke-ScriptAnalyzer -Path $Path -Settings $Settings
}
$script, $rest = $args
$global:LASTEXITCODE = 0
& $script @rest
$code = $LASTEXITCODE
[System.IO.File]::WriteAllLines($env:DX_RULES, [string[]]@(Get-ScriptAnalyzerRule | ForEach-Object { $_.RuleName }))
exit $code
'@

$mustRunAlone = @('PSProvideCommentHelp', 'PSReservedCmdletChar', 'PSUseCmdletCorrectly', 'PSUseCorrectCasing')
$paths = @($fixture, $exporting, $noisy)
$failures = [System.Collections.Generic.List[string]]::new()

function Test-Match {
    param([string]$Rule, $Patterns)
    return @($Patterns | Where-Object { $_ -and $Rule -like $_ }).Count -gt 0
}

$starts = @(
    @{ Name = 'repo settings'; Settings = $settings; Noisy = 'PSAvoidUsingCmdletAliases,PSAvoidUsingWriteHost' },
    @{ Name = 'one excluded rule'; Settings = $oneExcluded; Noisy = 'PSAvoidUsingCmdletAliases' },
    @{ Name = 'two excluded rules'; Settings = $twoExcluded; Noisy = '' },
    @{ Name = 'no settings'; Settings = $null }
)
foreach ($start in $starts) {
    $env:DX_CALLS = Join-Path $env:TEST_TMPDIR "$($start.Name) calls.jsonl"
    $env:DX_RULES = Join-Path $env:TEST_TMPDIR "$($start.Name) rules.txt"
    $arguments = @(if ($start.Settings) { '--settings', $start.Settings }) + $paths
    $output = (& $pwsh -NoProfile -NonInteractive -File $recorder $script @arguments | Out-String).Trim()
    if ($LASTEXITCODE -ne 0) {
        throw "$($start.Name): exit ${LASTEXITCODE}: $output"
    }
    $table = @{ IncludeRules = @(); ExcludeRules = @() }
    if ($start.Settings) {
        $table = Import-PowerShellDataFile -LiteralPath $start.Settings
    }
    $enabled = @([System.IO.File]::ReadAllLines($env:DX_RULES) | Where-Object {
            (-not $table['IncludeRules'] -or (Test-Match $_ $table['IncludeRules'])) -and -not (Test-Match $_ $table['ExcludeRules'])
        })
    $calls = @([System.IO.File]::ReadAllLines($env:DX_CALLS) | ForEach-Object { $_ | ConvertFrom-Json })
    foreach ($path in $paths) {
        $seen = @{}
        foreach ($call in $calls | Where-Object { $_.Path -eq $path }) {
            $include = @($call.Include | Where-Object { $_ })
            $ran = @($enabled | Where-Object {
                    ($include.Count -eq 0 -or (Test-Match $_ $include)) -and -not (Test-Match $_ $call.Exclude)
                })
            if ($ran.Count -gt 1 -and @($ran | Where-Object { $mustRunAlone -contains $_ }).Count -gt 0) {
                $failures.Add("$($start.Name): $path ran $($ran -join ',') in one call")
            }
            foreach ($rule in $ran) {
                $seen[$rule] = 1 + $seen[$rule]
            }
        }
        foreach ($rule in $enabled) {
            if ($seen[$rule] -ne 1) {
                $failures.Add("$($start.Name): $path ran $rule $([int]$seen[$rule]) times, want once")
            }
        }
    }
    if ($start.Settings) {
        $files = @(($output | ConvertFrom-Json).files)
        $want = @('', 'PSProvideCommentHelp,PSReservedCmdletChar', $start.Noisy)
        for ($i = 0; $i -lt $paths.Count; $i++) {
            $got = @($files[$i].diagnostics | ForEach-Object { $_.rule } | Sort-Object) -join ','
            if ($got -ne $want[$i]) {
                $failures.Add("$($start.Name): $($paths[$i]): want the rules '$($want[$i])', got '$got'")
            }
        }
    }
}

if ($failures.Count -gt 0) {
    [Console]::Error.WriteLine($failures -join "`n")
    exit 1
}
exit 0
