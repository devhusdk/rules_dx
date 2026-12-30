[CmdletBinding(SupportsShouldProcess)]
param(
    [string[]]$Path,
    [string]$Name,
    [object]$Value,
    [switch]$Force,
    [pscredential]$Credential
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

New-Item -ItemType Directory @PSBoundParameters
