Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

Import-Module (Join-Path $PSScriptRoot "Greet.psm1") -Force
Import-Module DxCoverage

Invoke-DxPester -Path (Join-Path $PSScriptRoot "pass.Describe.ps1")
