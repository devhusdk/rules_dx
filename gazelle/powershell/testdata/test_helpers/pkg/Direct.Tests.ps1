Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

. "$PSScriptRoot/Helper.ps1"
if ((Get-Two) -ne 2) { exit 1 }
