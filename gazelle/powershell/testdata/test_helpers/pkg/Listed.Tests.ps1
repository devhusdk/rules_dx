Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

Import-Module DxCoverage

$file = Join-Path $PSScriptRoot 'Listed.Describe.ps1'
Invoke-DxPester -Path $file
