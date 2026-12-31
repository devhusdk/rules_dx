Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

Import-Module DxCoverage

$DxTest = Get-DxTestScript -Rlocation '{SCRIPT}'
$DxTestErrors = Get-DxErrorOutput

Set-StrictMode -Off
$ErrorActionPreference = 'Continue'

if ($DxTest.HoldsPesterBlocks) {
    Invoke-DxPester -Path ([WildcardPattern]::Escape($DxTest.Path))
    return
}

$DxTestPath = $ExecutionContext.InvokeCommand.GetCommand($DxTest.Path, 'ExternalScript').Path
$DxTestErrorCount = $Error.Count
$DxTestArguments = $args
$DxTestRun = @{ Succeeded = $false }
$DxPesterRun = Watch-DxPesterRun
& {
    & $DxTest.Path @DxTestArguments | Out-Default
    $DxTestRun.Succeeded = $?
} 2>&1 | & $DxTestErrors.Command -Found $DxTestErrors.Found

if ($DxPesterRun.Path.Count) {
    [Console]::Error.WriteLine("$($DxPesterRun.Path -join ', ') has a failed test or no tests.")
    exit 1
}
if (-not $DxTestRun.Succeeded) {
    if ($LASTEXITCODE -eq 0 -and $Error.Count -gt $DxTestErrorCount -and
        "$($Error[0].ScriptStackTrace)".Contains(", ${PSCommandPath}:") -and
        -not "$($Error[0].ScriptStackTrace)".Contains(", ${DxTestPath}:")) {
        exit 1
    }
    if ($LASTEXITCODE) {
        exit $LASTEXITCODE
    }
}
if ($DxTestErrors.Found.UnknownCommand) {
    [Console]::Error.WriteLine("$($DxTest.Path) used a command or a file that PowerShell did not find. If the test needs a file, add it to data. If the command may be missing, catch the error.")
    exit 1
}
