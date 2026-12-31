BeforeAll {
    Import-Module BazelRunfiles

    function Invoke-Subject {
        param([string]$Rlocation, [string]$SourcedFile)
        $file = Join-Path $TestDrive 'exited_prematurely'
        $start = [System.Diagnostics.ProcessStartInfo]::new((Resolve-BazelRunfile $Rlocation))
        $start.Environment['TEST_PREMATURE_EXIT_FILE'] = $file
        $start.Environment['SOURCED_FILES'] = $SourcedFile
        $null = $start.Environment.Remove('XML_OUTPUT_FILE')
        $process = [System.Diagnostics.Process]::Start($start)
        $process.WaitForExit()
        $state = if (Test-Path -LiteralPath $file) { 'left' } else { 'deleted' }
        "exit $($process.ExitCode), file $state"
    }
}

Describe 'the file that makes Bazel fail a test' {
    It '<Name>' -ForEach @(
        @{ Name = 'stays when a test ends the process'; Test = $env:EXITING_TEST; File = ''; Expected = 'exit 0, file left' }
        @{ Name = 'goes when a test fails'; Test = $env:FAILING_TEST; File = ''; Expected = 'exit 1, file deleted' }
        @{ Name = 'stays when a sourced test ends the process'; Test = $env:SOURCED_TEST; File = 'Exiting.Tests.ps1'; Expected = 'exit 0, file left' }
        @{ Name = 'goes when a sourced test fails'; Test = $env:SOURCED_TEST; File = 'Fail.Describe.ps1'; Expected = 'exit 1, file deleted' }
        @{ Name = 'goes when a sourced test passes'; Test = $env:SOURCED_TEST; File = 'DescribePlain.ps1'; Expected = 'exit 0, file deleted' }
    ) {
        Invoke-Subject $Test $File | Should -Be $Expected
    }
}
