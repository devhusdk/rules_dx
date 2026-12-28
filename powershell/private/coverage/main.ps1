Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

Import-Module DxCoverage

$DxTest = Get-DxTestScript -Rlocation '{SCRIPT}'

Set-StrictMode -Off
$ErrorActionPreference = 'Continue'

if ($DxTest.HoldsPesterBlocks) {
    Invoke-DxPester -Path ([WildcardPattern]::Escape($DxTest.Path))
    return
}

$DxTestErrorCount = $Error.Count
& $DxTest.Path @args
if (-not $?) {
    if ($Error.Count -gt $DxTestErrorCount -and $Error[0].Exception -is [System.Management.Automation.ParseException]) {
        exit 1
    }
    exit $LASTEXITCODE
}
