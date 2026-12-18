BeforeAll {
    $script:Module = Join-Path $PSScriptRoot 'WithoutSymlinks.psm1'
    Import-Module $script:Module
    $script:Pwsh = [Environment]::ProcessPath
    $script:Work = Join-Path $env:TEST_TMPDIR ([Guid]::NewGuid().ToString('N'))
    $null = New-Item -ItemType Directory -Path $script:Work

    function Invoke-Program([string]$File, [string[]]$Arguments) {
        $start = [Diagnostics.ProcessStartInfo]::new($File)
        foreach ($argument in $Arguments) { $start.ArgumentList.Add($argument) }
        $start.RedirectStandardOutput = $true
        $process = [Diagnostics.Process]::Start($start)
        $output = $process.StandardOutput.ReadToEnd()
        $process.WaitForExit()
        [pscustomobject]@{ ExitCode = $process.ExitCode; Output = $output }
    }
}

Describe 'Disable-DeveloperMode' {
    BeforeEach {
        $script:Key = "HKCU:\Software\dx-without-symlinks-$([Guid]::NewGuid().ToString('N'))"
        $null = New-Item -Path $script:Key
    }

    AfterEach {
        Remove-Item -Path $script:Key
    }

    It 'turns Developer Mode <Before> into <After> when ephemeral is <Ephemeral>' -ForEach @(
        @{ Before = 1; Ephemeral = $true; After = 0 }
        @{ Before = 0; Ephemeral = $true; After = 0 }
        @{ Before = 0; Ephemeral = $false; After = 0 }
    ) {
        Set-ItemProperty -Path $script:Key -Name AllowDevelopmentWithoutDevLicense -Value $Before
        Disable-DeveloperMode -Key $script:Key -Ephemeral $Ephemeral
        Get-ItemPropertyValue -Path $script:Key -Name AllowDevelopmentWithoutDevLicense | Should -Be $After
    }

    It 'refuses to change a machine that is not ephemeral' {
        Set-ItemProperty -Path $script:Key -Name AllowDevelopmentWithoutDevLicense -Value 1
        { Disable-DeveloperMode -Key $script:Key -Ephemeral $false } | Should -Throw '*only a GitHub-hosted runner*'
        Get-ItemPropertyValue -Path $script:Key -Name AllowDevelopmentWithoutDevLicense | Should -Be 1
    }

    It 'leaves a key without the value alone' {
        Disable-DeveloperMode -Key $script:Key -Ephemeral $false
        (Get-Item -Path $script:Key).ValueCount | Should -Be 0
    }
}

Describe 'Revoke-TokenPrivilege' {
    It 'takes the privilege from the process and the processes it starts' {
        $revoke = "Import-Module '$script:Module'; Revoke-TokenPrivilege -Name SeIncreaseWorkingSetPrivilege"
        $nested = "$revoke; & '$script:Pwsh' -NoProfile -NonInteractive -Command `"$revoke`""
        $run = Invoke-Program $script:Pwsh @('-NoProfile', '-NonInteractive', '-Command', $nested)
        $run.ExitCode | Should -Be 0
        $run.Output.Trim() -split '\s+' | Should -Be @('True', 'False')
    }

    It 'fails on an unknown privilege' {
        { Revoke-TokenPrivilege -Name SeNoSuchPrivilege } | Should -Throw
    }
}

Describe 'Invoke-WithoutSymlink' {
    BeforeEach {
        $script:Marker = Join-Path $script:Work ([Guid]::NewGuid().ToString('N'))
        $script:Arguments = @{
            DeveloperModeKey = 'HKCU:\Software\dx-no-such-key'
            Ephemeral        = $false
            Command          = @($script:Pwsh, '-NoProfile', '-NonInteractive', '-Command', "[IO.File]::WriteAllText('$script:Marker', 'ran'); exit 7")
        }
    }

    It 'runs the command and returns its exit code once no symlink can be made' {
        Mock -ModuleName WithoutSymlinks Test-SymlinkCreation { $false }
        Invoke-WithoutSymlink @script:Arguments | Should -Be 7
        Get-Content -Raw -Path $script:Marker | Should -Be 'ran'
    }

    It 'does not start the command while a symlink can still be made' {
        Mock -ModuleName WithoutSymlinks Test-SymlinkCreation { $true }
        { Invoke-WithoutSymlink @script:Arguments } | Should -Throw '*can still create a symlink*'
        Test-Path -Path $script:Marker | Should -BeFalse
    }
}

Describe 'Install-GuardedBash' {
    It 'puts a bash on the path that hands every argument to the guard and returns its exit code' {
        $guard = Join-Path $script:Work 'guard.ps1'
        [IO.File]::WriteAllText($guard, 'ConvertTo-Json -Compress -InputObject $args; exit 9')
        $pathFile = Join-Path $script:Work 'github_path'
        $directory = Join-Path $script:Work 'guarded bash'
        Install-GuardedBash -Bash 'C:\Git dir\bash.exe' -Directory $directory -Guard $guard -PathFile $pathFile
        Get-Content -Path $pathFile | Should -Be $directory
        $run = Invoke-Program (Join-Path $directory 'bash.cmd') @('--noprofile', '--norc', '-e', '-o', 'pipefail', 'D:\a\_temp\step.sh')
        $run.ExitCode | Should -Be 9
        $run.Output | ConvertFrom-Json | Should -Be @('C:\Git dir\bash.exe', '--noprofile', '--norc', '-e', '-o', 'pipefail', 'D:\a\_temp\step.sh')
    }
}
