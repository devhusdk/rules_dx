Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
Import-Module DepMod
$runtimeModule = 'DataMod'
Import-Module $runtimeModule
Write-Output (Get-DepGreeting)
Write-Output (Get-DataGreeting)
