Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

Import-Module (Join-Path $PSScriptRoot 'WindowsRunner.psm1')

# Why: the page file on C: starts at 3 GB and grows with the memory that Bazel, its workers and actions commit, until C: is full and the runner is lost.
Add-PageFile -Path 'D:\dx-pagefile.sys' -Bytes 16GB
$drive = if ($env:DX_BAZEL_DRIVE) { $env:DX_BAZEL_DRIVE } else { 'D:' }
Use-TemporaryDirectory -Path "$drive\dx-temp" -EnvironmentFile $env:GITHUB_ENV
