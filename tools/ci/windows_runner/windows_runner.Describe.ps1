BeforeAll {
    Import-Module (Join-Path $PSScriptRoot 'WindowsRunner.psm1')
    $script:Work = Join-Path $env:TEST_TMPDIR ([Guid]::NewGuid().ToString('N'))
    $null = New-Item -ItemType Directory -Path $script:Work
}

Describe 'Add-PageFile' {
    It 'reports why Windows refuses a page file' {
        $path = Join-Path $script:Work 'missing\page.sys'
        $failure = { Add-PageFile -Path $path -Bytes 16MB } | Should -Throw -PassThru
        $failure.Exception.GetBaseException() | Should -BeOfType [ComponentModel.Win32Exception]
        Test-Path -LiteralPath $path | Should -BeFalse
    }
}

Describe 'Use-TemporaryDirectory' {
    It 'creates the directory and names it for later steps' {
        $path = Join-Path $script:Work 'temp'
        $file = Join-Path $script:Work 'env'
        [IO.File]::WriteAllText($file, "KEPT=1`n")
        Use-TemporaryDirectory -Path $path -EnvironmentFile $file
        Use-TemporaryDirectory -Path $path -EnvironmentFile $file
        Test-Path -LiteralPath $path -PathType Container | Should -BeTrue
        Get-Content -LiteralPath $file | Select-Object -Unique | Should -Be @('KEPT=1', "TEMP=$path", "TMP=$path")
    }
}
