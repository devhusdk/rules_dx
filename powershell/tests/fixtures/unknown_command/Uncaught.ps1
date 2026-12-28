Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

function Invoke-MissingTool {
    missing-tool
    Write-Output 'the function went on'
}

$ErrorActionPreference = 'Continue'

switch ($args[0]) {
    'missing_file' {
        . "$PSScriptRoot/Missing.ps1"
        if ((Get-Two) -ne 3) {
            exit 1
        }
    }
    'exit_zero' {
        missing-tool
        exit 0
    }
    'at_the_end' {
        missing-tool
    }
    'in_function' {
        Invoke-MissingTool
    }
    'other_catch' {
        try {
            missing-tool
        }
        catch [System.IO.IOException] {
            Write-Output 'not this error'
        }
    }
}
