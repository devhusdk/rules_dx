Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

Import-Module (Join-Path $PSScriptRoot 'Greeter.psm1') -Force
Import-Module DxCoverage

Invoke-DxPester -Path (Join-Path $PSScriptRoot 'Greeter.Describe.ps1')
