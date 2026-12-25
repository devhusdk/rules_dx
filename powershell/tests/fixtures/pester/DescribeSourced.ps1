Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

Import-Module Pester -RequiredVersion 5.7.1

function Invoke-EmptyBlock {
    . (Join-Path $PSScriptRoot 'Empty.Describe.ps1')
}

Invoke-EmptyBlock
