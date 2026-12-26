Import-Module Price
. $PSScriptRoot/Format.ps1
function Get-Total { Format-Total ((Get-Price) + 1) }
