Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

function Invoke-UnusedBlock {
    Describe 'a block that never runs' {
    }
}

Write-Output 'the script ran'
exit 3
