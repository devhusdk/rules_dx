BeforeAll {
    $script:Greeting = 'hello'
}

Describe 'a normal Pester file' {
    It 'greets' {
        $script:Greeting | Should -Be 'hello'
    }
}
