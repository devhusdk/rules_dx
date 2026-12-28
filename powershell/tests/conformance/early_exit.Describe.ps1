Describe 'Get-Greeting' {
    It 'exits before the suite ends' {
        if ($env:EXIT_EARLY) {
            exit 0
        }
    }
}
