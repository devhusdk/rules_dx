Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

Import-Module View
if ((Get-Total) -ne 'total 2') { exit 1 }
