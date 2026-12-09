BeforeAll {
    Import-Module DxCoverage -Force
    $script:SavedManifest = $env:RUNFILES_MANIFEST_FILE
}

AfterAll {
    $env:RUNFILES_MANIFEST_FILE = $script:SavedManifest
}

Describe "Get-DxRunfilesPath" {
    It "resolves plain and escaped manifest lines" {
        $dir = Join-Path $env:TEST_TMPDIR ([System.Guid]::NewGuid().ToString('N'))
        New-Item -ItemType Directory -Path $dir | Out-Null
        $env:RUNFILES_MANIFEST_FILE = Join-Path $dir 'MANIFEST'
        $lines = @('_main/plain.ps1 /real/plain.ps1', ' _main/my\sdir/a\bb.ps1 /real/my dir/a\bb.ps1')
        [System.IO.File]::WriteAllText($env:RUNFILES_MANIFEST_FILE, ($lines -join "`n") + "`n")
        InModuleScope DxCoverage { Get-DxRunfilesPath '_main/plain.ps1' } |
            Should -Be ([System.IO.Path]::GetFullPath('/real/plain.ps1'))
        InModuleScope DxCoverage { Get-DxRunfilesPath '_main/my dir/a\b.ps1' } |
            Should -Be ([System.IO.Path]::GetFullPath('/real/my dir/a\b.ps1'))
    }
}
