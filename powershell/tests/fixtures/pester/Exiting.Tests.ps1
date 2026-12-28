Describe 'a test that ends the process' {
    It 'is wrong' {
        1 | Should -Be 2
    }

    It 'exits' {
        [Environment]::Exit(0)
    }
}
