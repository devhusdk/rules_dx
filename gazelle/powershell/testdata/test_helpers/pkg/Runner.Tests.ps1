Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

Import-Module DxCoverage

Invoke-DxPester -Path (Join-Path $PSScriptRoot 'Runner.Describe.ps1')
