Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

Import-Module DxCoverage

Invoke-DxPester -Path (Join-Path $PSScriptRoot "empty.Describe.ps1")
