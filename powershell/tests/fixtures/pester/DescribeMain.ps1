Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

Import-Module Pester -RequiredVersion 5.7.1

Describe 'Describe in the main script' {
    It 'passes' {
        1 | Should -Be 1
    }
}
