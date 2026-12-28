Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

. "$PSScriptRoot/Helper.ps1"

function Invoke-Trapped {
    trap {
        'trapped'
        continue
    }
    missing-tool
}

function Invoke-Silenced {
    $ErrorActionPreference = 'SilentlyContinue'
    missing-tool
    @(Get-Command -Name missing-tool).Count
    'silenced'
}

$ErrorActionPreference = 'Continue'

$caught = try { missing-tool } catch { $_ }
Write-Output $caught

$results = @(
    Get-Two
    $caught.FullyQualifiedErrorId
    Invoke-Trapped
    Invoke-Silenced
    @(Get-Command -Name missing-tool).Count
    @(Get-Item -LiteralPath "$PSScriptRoot/missing.txt").Count
    & { missing-tool } 2>&1 | ForEach-Object { $_.FullyQualifiedErrorId }
) -join ' '

if ($results -ne '2 CommandNotFoundException trapped 0 silenced 0 0 CommandNotFoundException') {
    Write-Output $results
    exit 1
}
