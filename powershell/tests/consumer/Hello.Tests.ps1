#!/usr/bin/env pwsh
$ErrorActionPreference = "Stop"
Import-Module (Join-Path $PSScriptRoot "Greet.psm1") -Force
$greeting = Get-Greeting
if ($greeting -ne "hello powershell") {
    throw "unexpected greeting: $greeting"
}
