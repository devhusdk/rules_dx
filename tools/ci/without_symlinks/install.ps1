$ErrorActionPreference = 'Stop'

Import-Module (Join-Path $PSScriptRoot 'WithoutSymlinks.psm1')

$install = @{
    Bash      = (Get-Command -Name bash.exe -CommandType Application -TotalCount 1).Source
    Directory = Join-Path $env:RUNNER_TEMP 'without-symlinks'
    Guard     = Join-Path $PSScriptRoot 'without_symlinks.ps1'
    PathFile  = $env:GITHUB_PATH
}
Install-GuardedBash @install
