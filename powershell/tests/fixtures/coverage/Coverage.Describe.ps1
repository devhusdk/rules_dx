BeforeAll {
    Import-Module DxCoverage -Force
    $script:Saved = @{
        RUNFILES_MANIFEST_FILE         = $env:RUNFILES_MANIFEST_FILE
        RUNFILES_DIR                   = $env:RUNFILES_DIR
        DX_POWERSHELL_COVERAGE_SOURCES = $env:DX_POWERSHELL_COVERAGE_SOURCES
    }

    function New-TestManifest {
        param([string[]]$Line)
        $dir = Join-Path $env:TEST_TMPDIR ([System.Guid]::NewGuid().ToString('N'))
        New-Item -ItemType Directory -Path $dir | Out-Null
        $path = Join-Path $dir 'MANIFEST'
        [System.IO.File]::WriteAllText($path, ($Line -join "`n") + "`n")
        return $path
    }
}

AfterAll {
    foreach ($name in $script:Saved.Keys) {
        [System.Environment]::SetEnvironmentVariable($name, $script:Saved[$name])
    }
}

Describe "Get-DxRunfilesPath" {
    It "resolves plain and escaped manifest lines" {
        $env:RUNFILES_MANIFEST_FILE = New-TestManifest @('_main/plain.ps1 /real/plain.ps1', ' _main/my\sdir/a\bb.ps1 /real/my dir/a\bb.ps1')
        InModuleScope DxCoverage { Get-DxRunfilesPath '_main/plain.ps1' } |
            Should -Be ([System.IO.Path]::GetFullPath('/real/plain.ps1'))
        InModuleScope DxCoverage { Get-DxRunfilesPath '_main/my dir/a\b.ps1' } |
            Should -Be ([System.IO.Path]::GetFullPath('/real/my dir/a\b.ps1'))
    }
}

Describe "Get-DxCoverageSource" {
    It "reads the sources list through the manifest without a runfiles tree" {
        $sources = Join-Path $env:TEST_TMPDIR ([System.Guid]::NewGuid().ToString('N'))
        [System.IO.File]::WriteAllText($sources, "_main/pkg/a.ps1`tpkg/a.ps1`n")
        $env:RUNFILES_DIR = Join-Path $env:TEST_TMPDIR 'missing.runfiles'
        $env:DX_POWERSHELL_COVERAGE_SOURCES = '_main/pkg/t.coverage_sources'
        $env:RUNFILES_MANIFEST_FILE = New-TestManifest @("_main/pkg/t.coverage_sources $sources", '_main/pkg/a.ps1 /real/pkg/a.ps1')
        $found = @(InModuleScope DxCoverage { Get-DxCoverageSource })
        $found.Count | Should -Be 1
        $found[0].Path | Should -Be ([System.IO.Path]::GetFullPath('/real/pkg/a.ps1'))
        $found[0].Name | Should -Be 'pkg/a.ps1'
    }
}
