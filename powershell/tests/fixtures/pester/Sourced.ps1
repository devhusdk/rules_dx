Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

Import-Module Pester -RequiredVersion 5.7.1

if ($env:PESTER_RUN_EXIT) {
    $PesterPreference = New-PesterConfiguration
    $PesterPreference.Run.Exit = $true
}

foreach ($file in $env:SOURCED_FILES -split ' ') {
    . (Join-Path $PSScriptRoot $file)
}
