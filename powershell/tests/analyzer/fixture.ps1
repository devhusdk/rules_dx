Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$items = Get-ChildItem -Path $PSScriptRoot -Recurse | Where-Object { $_.Length -gt 0 }
$items | Sort-Object -Property Name | Select-Object -First 3 | ForEach-Object { $_.FullName }
Compress-Archive -Path $PSScriptRoot -DestinationPath (Join-Path $env:TEMP 'x.zip') -WhatIf
Test-Path -Path $PSScriptRoot
