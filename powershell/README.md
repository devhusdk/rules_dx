# PowerShell

This directory helps you build, run and test PowerShell code with rules_dx.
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

1. Run `dx generate --apply`. It writes `powershell.lock.json` with the digest
   of each package and adds the hub to `MODULE.bazel`. `@psgallery` is a hub:
   one Bazel repository that holds a target for every locked package.
2. Depend on a module as `@psgallery//Pester`. `dx generate --apply` writes that
   line for a module that your code imports.

A wrong digest fails the fetch.

Does the project already list its modules in `requirements.psd1`,
`*.depend.psd1`, `RequiredModules.psd1` or in `RequiredModules` of a module
manifest? `dx init --apply` writes `PSGallery.requirements.psd1` from them, with
the newest version that fits and the modules those modules need.

### Runfiles

Runfiles are the files Bazel places beside a program when it runs, such as
its `data`. Put `@rules_dx//powershell:runfiles` in `deps` and look a file up
by its runfiles path:

```powershell
Import-Module BazelRunfiles

$path = Resolve-BazelRunfile '_main/app/data.txt'
```

- `Resolve-BazelRunfile` works with a runfiles directory and with a manifest
  only (`RUNFILES_MANIFEST_ONLY=1`).
- It returns `$null` when the manifest does not list the path.
- An apparent repository name, like `my_dep/file.txt`, maps through the repo
  mapping. Pass `-SourceRepository` when the calling code lives in another
  repository.
- `Get-BazelRunfilesEnvironment` returns the environment a child Bazel
  program needs to find the same runfiles.

## Generate

`dx generate --apply` writes a `powershell_library` per directory of `.psm1`
modules and a `powershell_test` per `*.Tests.ps1` script. The
`powershell/tests/fixtures/adopt_powershell` tree shows a full layout.

A module manifest (`.psd1`) can name files in `RequiredAssemblies`,
`TypesToProcess`, `FormatsToProcess`, `ScriptsToProcess` and `FileList`.
`dx generate` puts the ones it finds in `data` of the library, and scripts in
`srcs`. It prints each file it leaves out. When you write `data` yourself with
`glob`, add these files to it.

A module often loads its functions from a folder such as `Public/`:

```powershell
Get-ChildItem -Path (Join-Path $PSScriptRoot 'Public') -Filter '*.ps1' | ForEach-Object { . $_.FullName }
```

`dx generate` puts the scripts of that folder in `srcs` of the library. With
`-Recurse`, it takes the folders below it too. The folder must be named in the
`Get-ChildItem` line, below `$PSScriptRoot`. When the module names it through a
variable, add the folder to `srcs` yourself:

```starlark
load("@rules_dx//powershell:defs.bzl", "powershell_library")

powershell_library(
    name = "Greeter",
    srcs = ["Greeter.psm1"] + glob(["Public/*.ps1"]),
    visibility = ["//visibility:public"],
)
```

`dx generate` keeps the `glob`. Do not list the scripts one by one: it takes out
each line that has no `# keep`.

A PowerShell file that no other target lists goes in a
`powershell_source_library` named `powershell_files`, so dx checks it. When a module in
the directory starts to use the script, the script moves to the target of the module. If a
script has a `using module` line, add the module to `deps` by hand. `dx generate` keeps
these `deps`. See
[Files that are only checked](https://devhusdk.github.io/rules_dx/docs/cli/commands/generate.html#files-that-are-only-checked).

## Quality

### Pester

A Pester test file runs as it is, with the pinned Pester 5.7.1:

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

`dx generate --apply` writes its target:

```starlark
powershell_test(
    name = "greeter_test",
    srcs = ["Greeter.Tests.ps1"],
    deps = [":Greeter"],
)
```

- The test fails when an `It` fails, or when the file holds none. Skipped tests
  count as tests. It also fails when a test ends the process, as with
  `[Environment]::Exit(0)`.
- To run some of the tests, name them as `Describe.Context.It`, or give a part of
  that: `dx test //:greeter_test -- --test_filter=Get-Greeting.greets`. A name that
  holds a placeholder such as `<Name>` matches as you wrote it, not with its value.
- `dx generate` puts a script of the same folder that the tests dot-source in `data`,
  as in `. "$PSScriptRoot/Helper.ps1"`, and reads the modules it imports. Add any other
  file that the tests read to `data` yourself. A module that they import through a
  variable goes in `deps`, on a line that ends with `# keep`.

A script that needs its own setup can run the test files itself. Put the files in
`data` and `@rules_dx//powershell:dx_coverage` in `deps`:

```powershell
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

Import-Module DxCoverage

Invoke-DxPester -Path (Join-Path $PSScriptRoot 'Greeter.Describe.ps1')
```

`dx generate` reads the modules that these files import and writes them in `deps`. A file
that the script names, as above, also goes in `data`. When the script names it through a
variable, add it to `data` yourself.

- `Invoke-DxPester` ends the script with exit code 1 when a test fails, or
  when the files hold no test.
- A script that calls `Invoke-Pester` directly sets its own exit code. Make it
  exit with 1 when the `Result` is `Failed` or the `TotalCount` is 0.
- A script that runs `Describe` or `Context` only in a function, or in a file it
  dot-sources, fails: Pester does not report an empty file there. A script
  that sets `$ExecutionContext.InvokeCommand.PostCommandLookupAction` turns this
  check off.
- Every `powershell_test` can load the pinned Pester without listing it. A script
  that imports Pester itself gets the version you list in `deps` instead.
- A script that does not use Pester is one test: its exit code.
- Such a script also fails when it uses a command or dot-sources a file that
  PowerShell does not find, even if it ends with `exit 0`. Catch the error, or probe with
  `Get-Command -ErrorAction SilentlyContinue`, when the command may be missing.

### Formatting and linting

The default policy formats and lints the `powershell` family with
`psscriptanalyzer` and lints it with `typos`:

```sh
bazel run @rules_dx//dx/launch:dx -- format //scripts/...
bazel run @rules_dx//dx/launch:dx -- lint //scripts/...
```

- Format runs `Invoke-Formatter`. `dx check --apply` rewrites scripts that
  would change.
- A script that does not parse is reported and never rewritten.
- Lint only checks; it never rewrites.

[Quality tools](../docs/cli/commands/quality-tools.md#powershell) covers the
extra rules.

### Run or turn off one check

To run one check of one target, name both:

```sh
dx lint //scripts:deploy
```

Use `dx format` for the other check.

To turn one check off for a target, add the tag `no-format` or `no-lint`.

Each PowerShell target also declares its checks as targets: `<name>.format`, `<name>.lint` and
`<name>.typecheck`. These names are reserved. If your `BUILD` file already has a
target with one of them, Bazel stops with an error that the name is already used.
Rename your target, or turn that check off with its tag.

## Coverage

A Pester test file, or a test that runs `Invoke-DxPester`, writes LCOV under `bazel coverage` and
`dx coverage`.

Only the first-party `.ps1` and `.psm1` sources the test depends on are
measured. A line counts as covered when Pester ran a command on it. Any
other test writes no coverage.

## Platforms

The [support matrix](https://devhusdk.github.io/rules_dx/docs/support-matrix.html) lists the platforms.
