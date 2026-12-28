Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

. (Join-Path $PSScriptRoot 'Deeper.ps1')
function Get-Two { Get-Number 2 }
