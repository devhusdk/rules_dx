BeforeAll {
    $script:Script = Join-Path $PSScriptRoot 'extract.ps1'
    $script:Fixture = Join-Path $PSScriptRoot 'fixture'
    $script:Pwsh = [Environment]::ProcessPath
    $script:Work = Join-Path ([IO.Path]::GetTempPath()) ('extract_script_' + [Guid]::NewGuid().ToString('N'))
    New-Item -ItemType Directory -Path $script:Work | Out-Null

    function Invoke-Extract {
        param([string[]]$Rels, [string]$Manifest = '', [string]$Name = 'out')
        $tsv = Join-Path $script:Work "$Name.tsv"
        $lines = foreach ($rel in $Rels) { (Join-Path $script:Fixture $rel) + "`t" + 'fixture/' + $rel }
        [IO.File]::WriteAllText($tsv, (($lines -join "`n") + "`n"))
        $out = Join-Path $script:Work "$Name.json"
        $err = Join-Path $script:Work "$Name.err"
        $arguments = @('-NoLogo', '-NoProfile', '-NonInteractive', '-File', $script:Script, '-Sources', $tsv, '-Out', $out)
        if ($Manifest) {
            $arguments += @('-Manifest', (Join-Path $script:Fixture $Manifest), '-ManifestRel', "fixture/$Manifest")
        }
        $process = Start-Process -FilePath $script:Pwsh -ArgumentList $arguments -NoNewWindow -PassThru -RedirectStandardError $err -RedirectStandardOutput (Join-Path $script:Work "$Name.stdout")
        $null = $process.Handle
        [pscustomobject]@{ Process = $process; Out = $out; Err = $err }
    }

    function Complete-Extract {
        param($Started)
        $Started.Process.WaitForExit()
        [pscustomobject]@{
            ExitCode = $Started.Process.ExitCode
            Out      = $Started.Out
            Stderr   = (Get-Content -Raw -Path $Started.Err)
        }
    }

    $script:LedgerFiles = @(
        'Ledger/Ledger.psm1',
        'Ledger/Private/Format-LedgerAmount.ps1',
        'Ledger/Public/Add-LedgerEntry.ps1',
        'Ledger/Public/Get-LedgerBalance.ps1',
        'Ledger/Public/Remove-LedgerEntry.ps1',
        'Ledger/Public/Test-LedgerBalance.ps1'
    )
    $script:AcceptedFiles = @(
        'Scoped/Scoped.psm1',
        'bad/DynamicExport.psm1',
        'bad/UndefinedExport.psm1',
        'bad/EmptyExport.psm1',
        'bad/CaseDuplicate.psm1',
        'bad/UsingModule.psm1',
        'bad/NamedBlocks.ps1'
    )

    function Get-AcceptedFile {
        param([string]$Rel)
        $run = $script:Runs.accepted
        $run.ExitCode | Should -Be 0 -Because $run.Stderr
        $found = @((Get-Content -Raw -Path $run.Out | ConvertFrom-Json).files | Where-Object { $_.rel -ceq "fixture/$Rel" })
        $found.Count | Should -Be 1
        $found[0]
    }

    $env:TEST_TMPDIR = $script:Work
    $started = [ordered]@{
        ledger   = Invoke-Extract -Rels $script:LedgerFiles -Manifest 'Ledger/Ledger.psd1' -Name 'ledger'
        second   = Invoke-Extract -Rels $script:LedgerFiles -Manifest 'Ledger/Ledger.psd1' -Name 'second'
        accepted = Invoke-Extract -Rels $script:AcceptedFiles -Name 'accepted'
        parse    = Invoke-Extract -Rels @('bad/ParseError.psm1') -Name 'parse'
        binary   = Invoke-Extract -Rels @('bad/Binary.psm1') -Manifest 'bad/Binary.psd1' -Name 'binary'
    }
    $script:Runs = @{}
    foreach ($key in $started.Keys) { $script:Runs[$key] = Complete-Extract $started[$key] }
}

AfterAll {
    Remove-Item -Recurse -Force -Path $script:Work
}

Describe 'extract.ps1' {
    It 'parses the Ledger module without importing it' {
        $run = $script:Runs.ledger
        $run.ExitCode | Should -Be 0
        Test-Path (Join-Path $script:Work 'imported') | Should -BeFalse
        $api = Get-Content -Raw -Path $run.Out | ConvertFrom-Json
        $api.schema | Should -Be 'dx.powershell.api/1'
        $api.pwsh | Should -Match '^\d+\.\d+\.\d+$'
        $api.manifest.module_version | Should -Be '1.4.0'
        @($api.files.functions.name) | Should -Contain 'Add-LedgerEntry'
    }

    It 'writes byte-identical JSON on every run' {
        $first = $script:Runs.ledger
        $second = $script:Runs.second
        $one = [IO.File]::ReadAllBytes($first.Out)
        $two = [IO.File]::ReadAllBytes($second.Out)
        [Convert]::ToBase64String($one) | Should -Be ([Convert]::ToBase64String($two))
        $one[-1] | Should -Be 10
        $one[0] | Should -Be ([byte][char]'{')
    }

    It 'strips the scope qualifier from function names' {
        $functions = (Get-AcceptedFile 'Scoped/Scoped.psm1').functions
        @($functions.name) | Should -Be @('Get-ScopedValue', 'Get-ScopedSecret', 'Set-ScopedGlobal')
        @($functions.scope) | Should -Be @('script', 'private', 'global')
    }

    It 'reports a parse error and writes nothing' {
        $run = $script:Runs.parse
        $run.ExitCode | Should -Be 1
        $run.Stderr.Trim() | Should -Be "docs_powershell: fixture/bad/ParseError.psm1:2: Missing ')' in function parameter list."
        Test-Path $run.Out | Should -BeFalse
    }

    It 'records a dynamic export as dynamic' {
        (Get-AcceptedFile 'bad/DynamicExport.psm1').exports.kind | Should -Be 'dynamic'
    }

    It 'records literal exports as written' {
        $exports = (Get-AcceptedFile 'bad/UndefinedExport.psm1').exports
        $exports.kind | Should -Be 'literal'
        @($exports.functions) | Should -Be @('Get-Thing', 'Get-Missing')
    }

    It 'records an empty export list' {
        $exports = (Get-AcceptedFile 'bad/EmptyExport.psm1').exports
        $exports.kind | Should -Be 'literal'
        @($exports.functions).Count | Should -Be 0
    }

    It 'records both case variants of a function' {
        @((Get-AcceptedFile 'bad/CaseDuplicate.psm1').functions.name) | Should -Be @('Get-Thing', 'Get-THING')
    }

    It 'reads a binary RootModule without loading it' {
        $run = $script:Runs.binary
        $run.ExitCode | Should -Be 0
        (Get-Content -Raw -Path $run.Out | ConvertFrom-Json).manifest.root_module | Should -Be 'Binary.dll'
    }

    It 'tolerates a using module statement whose module is absent' {
        @((Get-AcceptedFile 'bad/UsingModule.psm1').unresolved_uses) | Should -Be @('using module NotInstalledAnywhere')
    }

    It 'accepts a file made only of named blocks' {
        @((Get-AcceptedFile 'bad/NamedBlocks.ps1').functions).Count | Should -Be 0
    }

    It 'never imports, dot-sources or invokes code' {
        $text = Get-Content -Raw -Path $script:Script
        $text | Should -Not -Match 'Import-Module|Import-PowerShellDataFile|Invoke-Expression|(?m)^\s*\.\s|&\s'
    }
}
