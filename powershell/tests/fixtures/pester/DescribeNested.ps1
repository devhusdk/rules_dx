Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

Import-Module Pester -RequiredVersion 5.7.1

if ($PSVersionTable.PSVersion.Major -ge 7) {
    Pester\Describe 'Describe in an if statement' {
        It 'passes' {
            1 | Should -Be 1
        }
    }
}
