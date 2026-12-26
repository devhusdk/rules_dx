. "$PSScriptRoot/Private.ps1"

function Get-Greeting {
    $usage = @"
Import-Module HereStringDecoy
$PSScriptRoot
"@
    Write-Verbose $usage
    return 'hello'
}
