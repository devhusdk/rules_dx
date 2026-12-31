Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

Import-Module DxCoverage

Invoke-DxPester -Path (Join-Path $PSScriptRoot 'windows_runner.Describe.ps1')
