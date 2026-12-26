Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

Import-Module Pester -RequiredVersion 5.7.1

$block = Get-Command Describe
& $block 'a block that runs through a variable' {
}
