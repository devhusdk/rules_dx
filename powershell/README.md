# PowerShell

Build, run and test PowerShell code with rules_dx.
The [PowerShell page](https://devhusdk.github.io/rules_dx/docs/languages/powershell.html) shows setup, every rule and the tools dx runs.

## Dependencies

### Gallery modules

List each PowerShell Gallery module with its exact version in
`PSGallery.requirements.psd1`:

```powershell
@{
    Pester = '5.7.1'
}
```

Run `dx generate --apply`. It writes `powershell.lock.json` with each package's
digest and adds the `@psgallery` hub (a Bazel repository with a target per locked
package) to `MODULE.bazel`. Depend on a module as `@psgallery//Pester`; dx adds
that line for modules your code imports.

If you already have `requirements.psd1`, `*.depend.psd1`, `RequiredModules.psd1`
or `RequiredModules` in a module manifest, `dx init --apply` writes
`PSGallery.requirements.psd1` from them.

### Runfiles

Runfiles are the files Bazel places beside a program when it runs, such as its
`data`. Add `@rules_dx//powershell:runfiles` to `deps`:

```powershell
Import-Module BazelRunfiles

$path = Resolve-BazelRunfile '_main/app/data.txt'
```

It returns `$null` for a path the manifest does not list. Pass `-SourceRepository`
when the caller lives in another repository, and use
`Get-BazelRunfilesEnvironment` to start a child Bazel program.

## Generate

`dx generate --apply` writes a `powershell_library` per directory of `.psm1`
modules and a `powershell_test` per `*.Tests.ps1` script.

Files named in a module manifest (`RequiredAssemblies`, `TypesToProcess`,
`FormatsToProcess`, `ScriptsToProcess`, `FileList`) go into `data` or `srcs`; it
prints any it leaves out. A folder of scripts loaded with
`Get-ChildItem (Join-Path $PSScriptRoot 'Public')` goes into `srcs` too. If the
module names the folder through a variable, add it yourself with a `glob`:

```starlark
load("@rules_dx//powershell:defs.bzl", "powershell_library")

powershell_library(
    name = "Greeter",
    srcs = ["Greeter.psm1"] + glob(["Public/*.ps1"]),
    visibility = ["//visibility:public"],
)
```

Don't list the scripts one by one: dx removes lines without `# keep`.

Other PowerShell files go into a `powershell_source_library` named
`powershell_files` so dx still
[checks them](https://devhusdk.github.io/rules_dx/docs/cli/commands/generate.html#files-that-are-only-checked).
For a `using module` line in one of them, add the dep by hand.

## Tests

A Pester 5.7.1 test file runs as it is:

```powershell
BeforeAll {
    Import-Module (Join-Path $PSScriptRoot 'Greeter.psm1') -Force
}

Describe 'Get-Greeting' {
    It 'greets by name' {
        Get-Greeting -Name 'dx' | Should -Be 'hello dx'
    }
}
```

```starlark
powershell_test(
    name = "greeter_test",
    srcs = ["Greeter.Tests.ps1"],
    deps = [":Greeter"],
)
```

The test fails when an `It` fails, the file has none, or the process exits early.
Filter with `Describe.Context.It` or part of it:
`dx test //:greeter_test -- --test_filter=Get-Greeting.greets`.

dx puts scripts your tests dot-source from the same folder into `data`. Add other
files the tests read yourself; a module imported through a variable goes in `deps`
with `# keep`.

To run Pester from your own script, put the test files in `data` and
`@rules_dx//powershell:dx_coverage` in `deps`:

```powershell
Import-Module DxCoverage

Invoke-DxPester -Path (Join-Path $PSScriptRoot 'Greeter.Describe.ps1')
```

`Invoke-DxPester` exits 1 on a failure or an empty run. If you call
`Invoke-Pester` directly, exit 1 yourself when `Result` is `Failed` or
`TotalCount` is 0. A script that dot-sources Pester files fails when one of them has
a failed test or no tests, but writes no report or coverage for them and ignores
`--test_filter`. A script without Pester is a single test, and also fails on an
unknown command or dot-sourced file.

## Quality

`psscriptanalyzer` formats and lints, and `typos` lints:

```sh
dx format //scripts/...
dx lint //scripts/...
```

A script that does not parse is reported, not rewritten. See
[Quality tools](../docs/cli/commands/quality-tools.md#powershell) for the extra
rules.

### Run or turn off one check

`dx lint //scripts:deploy` checks one target. Tag it `no-format` or `no-lint` to
turn a check off. The target names `<name>.format`, `<name>.lint` and
`<name>.typecheck` are reserved.

## Coverage

Pester tests, and scripts that use `Invoke-DxPester`, write LCOV under
`bazel coverage` and `dx coverage` for your own `.ps1` and `.psm1` dependencies.

## Platforms

See the [support matrix](https://devhusdk.github.io/rules_dx/docs/support-matrix.html).
