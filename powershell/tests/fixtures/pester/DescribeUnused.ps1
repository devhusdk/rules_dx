Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

Import-Module Pester -RequiredVersion 5.7.1

function Invoke-UnusedBlock {
    Describe 'a block that never runs' {
    }
}

if (-not (Get-Command Invoke-UnusedBlock)) {
    throw 'the function is not defined'
}

if (-not (Get-Help Describe)) {
    throw 'Describe has no help'
}

if (-not $ExecutionContext.InvokeCommand.GetCommand('Describe', 'All')) {
    throw 'Describe is not a command'
}
