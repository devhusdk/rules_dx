BeforeAll {
    Import-Module (Join-Path $PSScriptRoot 'Greeter.psm1') -Force
}

Describe 'Get-PesterGreeting' {
    It 'greets <Name>' -ForEach @(@{ Name = 'dx' }, @{ Name = 'bazel' }) {
        Get-PesterGreeting -Name $Name | Should -Be "hello $Name"
    }
    It 'is wrong' {
        1 + 1 | Should -Be 3
    }
    It 'waits' -Skip {
    }
    Context 'with a broken setup' {
        BeforeAll {
            throw 'no setup'
        }
        It 'does not run' {
        }
    }
}
