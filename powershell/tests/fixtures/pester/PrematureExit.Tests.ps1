BeforeAll {
    Import-Module BazelRunfiles

    function Invoke-Subject {
        param([string]$Rlocation)
        $file = Join-Path $TestDrive 'exited_prematurely'
        $start = [System.Diagnostics.ProcessStartInfo]::new((Resolve-BazelRunfile $Rlocation))
        $start.Environment['TEST_PREMATURE_EXIT_FILE'] = $file
        $null = $start.Environment.Remove('XML_OUTPUT_FILE')
        $process = [System.Diagnostics.Process]::Start($start)
        $process.WaitForExit()
        $state = if (Test-Path -LiteralPath $file) { 'left' } else { 'deleted' }
        "exit $($process.ExitCode), file $state"
    }
}

Describe 'the file that makes Bazel fail a test' {
    It 'stays when a test ends the process' {
        Invoke-Subject $env:EXITING_TEST | Should -Be 'exit 0, file left'
    }

    It 'goes when a test fails' {
        Invoke-Subject $env:FAILING_TEST | Should -Be 'exit 1, file deleted'
    }
}
