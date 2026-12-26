Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

Import-Module (Join-Path $PSScriptRoot 'Greet.psm1') -Force
Import-Module Pester -MinimumVersion 5.7.1
# Import-Module CommentDecoy
