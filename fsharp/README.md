# F#

This directory helps you build, run and test F# code with rules_dx.
The [F# page](https://devhusdk.github.io/rules_dx/docs/languages/fsharp.html) shows setup, every rule and the tools dx runs.

## Dependencies

### Compile order

F# compiles files in the order you list them. List `srcs` in that order. The
`# do not sort` line keeps buildifier, the BUILD file formatter, from sorting
the list:

```python
fsharp_library(
    name = "order_lib",
    # do not sort: F# compile order, dependencies first
    srcs = [
        "Helper.fs",
        "Demo.fs",
    ],
    deps = ["@nuget//fsharp.core"],
)
```

`dx generate` works out the order from the sources and writes the
`# do not sort` line for you. It ignores the `Compile` items of a `.fsproj`. A
file comes after every sibling it uses:

- a type, exception or nested module that a sibling declares, named plainly
  (`{ b: Item }`) or qualified (`Helper.suffix`);
- a sibling's file-level module (`module Demo.Types`), by `open` or by name;
- a sibling found by `open`, matched by file name.

A folder with a `.fsproj` file takes the sources of its subfolders, compiled in
the order of its `Compile` items where no dependency says otherwise. When the
project builds a program (`OutputType` `Exe` or `WinExe`, or a web project
without `OutputType`), it becomes one `fsharp_binary` named after the folder.

Elsewhere, a file with an `[<EntryPoint>]` function, or with top-level
statements and no namespace or module, gets its own `fsharp_binary` that depends
on the library of the directory.

A `Name.fsi` signature file goes right before its `Name.fs`. A `.fsi` without
a matching `.fs` fails. When two files need each other, generation stops and
names one edge, for example `A.fs -> B.fs (B)`. Split the directory or list
`srcs` by hand. The `fsharp/tests/fixtures/adopt_fsharp` tree shows a full
run.

### NuGet packages

When you have `.fsproj` files, `dx init --apply` moves their packages into one
`Directory.Packages.props` at the root.
[.NET projects](../docs/cli/commands/init.md#net-projects) lists what it moves.

Without them, list your packages in `Directory.Packages.props` yourself. It is
NuGet's file for package versions:

```xml
<Project>
  <PropertyGroup>
    <ManagePackageVersionsCentrally>true</ManagePackageVersionsCentrally>
  </PropertyGroup>
  <ItemGroup>
    <PackageVersion Include="Google.Protobuf" Version="3.37.1" />
    <PackageVersion Include="Newtonsoft.Json" Version="[13.0.3]" />
  </ItemGroup>
</Project>
```

A plain version such as `3.37.1` is the lowest one you accept. A version in
brackets, such as `[13.0.3]`, allows only that one. `nuget.lock.json` holds
the exact version of every package.

Then run `dx generate --apply`. It writes `nuget.lock.json`, adds the `@nuget`
hub to `MODULE.bazel` and fills in the `deps` of your targets. A hub is one
Bazel repository that holds a target for every locked package. Each package is
the label `@nuget//<lowercase package id>`. An `open` of a namespace gets the
package whose name, or whose assembly name, starts it, or else the package that
declares the namespace.

To add another package and refresh the lock:

```sh
dx add --apply nuget:Serilog
```

When your lock has `FSharp.Core`, `dx generate` adds `@nuget//fsharp.core` to
the `deps` of each F# target. A target without it gets the `FSharp.Core` of
rules_dx.

A project with `Sdk="Microsoft.NET.Sdk.Web"`, or code that opens a
`Microsoft.AspNetCore` namespace that no package provides, gets
`framework_references = ["Microsoft.AspNetCore.App"]`. List files such as
`appsettings.json` in the `content_files` of the `fsharp_binary`. `bazel run`
then sets `DOTNET_CONTENTROOT`, so ASP.NET finds them.

If two projects need different versions of one package, give one of them its
own directory with its own `Directory.Packages.props`. Declare its lock with a
second `nuget.lock` tag, named after the directory: `nuget_legacy` for
`legacy/`. Code uses the nearest `Directory.Packages.props` at or above it.

## Quality

`fantomas` formats, `fsharplint` and `typos` lint and `fsc` typechecks F# by
default. dx fetches all of them, so you install nothing:

```sh
dx format //app/...
dx lint //app/...
dx typecheck //app/...
```

To drop a tool, name it with a `-` in `MODULE.bazel`:

```starlark
dx = use_extension("@rules_dx//core:extensions.bzl", "dx")
dx.tools(language = "fsharp", format = ["-fantomas"])
```

The [config reference](../docs/cli/commands/config.md#dxtools) covers
`dx.tools`.

To choose your own lint rules, put a `fsharplint.json` in the workspace root. See
[configs you copy](../docs/cli/commands/config.md#configs-you-copy).

`fsc` compiles each target a second time with the pinned F# compiler and
reports its `FS` diagnostics. It checks every framework in a
`target_frameworks` list. When `target_frameworks` is a `select()`, only the
framework it resolves to is checked. It also turns on five warnings the
compiler leaves off: FS1182 (unused value), FS3390 (malformed XML doc comment),
FS3559 (type inferred as `obj`), FS3560 (copy-and-update that sets every field)
and FS3582 (function that shadows a union case). List a code in `nowarn` to
turn it off for one target. See the
[quality config table](https://devhusdk.github.io/rules_dx/docs/quality-configs.html#native-files).

Compiler warnings fail the build. Set `warnings_as_errors = False` on a target
to allow them. For the whole repository, add this line to `.bazelrc`:

```text
common --@rules_dx//config:warnings_as_errors=false
```

### Run or turn off one check

To run one check of one target, name both:

```sh
dx lint //app:server
```

Use `dx format` or `dx typecheck` for the other checks.

To turn one check off for a target, add the tag `no-format`, `no-lint` or `no-typecheck`.

Each F# target also declares its checks as targets: `<name>.format`, `<name>.lint` and
`<name>.typecheck`. These names are reserved. If your `BUILD` file already has a
target with one of them, Bazel stops with an error that the name is already used.
Rename your target, or turn that check off with its tag.

## Tests

A file whose name ends in `Test` or `Tests`, such as `ParserTests.fs`, or that has a
test attribute, such as `[<Fact>]`, gets its own `fsharp_test`. `dx generate` sets its `runner`, which starts the tests, and adds
the runner's package to `deps` when your lock has it:

| `runner`     | Tests    | Package                |
| ------------ | -------- | ---------------------- |
| `"nunit"`    | NUnit    | `NUnitLite`            |
| `"xunit"`    | xUnit v3 | `xunit.v3`             |
| `"xunit_v2"` | xUnit v2 | `xunit.runner.utility` |

Add a missing package, then generate again:

```sh
dx add --apply nuget:NUnitLite <version>
dx generate --apply
```

A test with its own `[<EntryPoint>]` starts itself and sets no `runner`, as does a
test of MSTest. When a file uses both NUnit and xUnit
and your lock has both packages, choose the `runner` yourself. `dx generate` then
adds its package.

An `fsharp_test` that runs xUnit v2, xUnit v3 or NUnit and contains no test fails.
So does one that runs MSTest: its own runner reports this. A filter that matches
nothing does not fail an xUnit or NUnit test. A skipped test counts as a test.
A test with its own `main` that runs no framework passes when it returns 0.

## Coverage

`bazel coverage` and `dx coverage` run F# tests under coverlet and write LCOV.
They cover the first-party assemblies that match `--instrumentation_filter`.
The test assembly counts only with `--instrument_test_targets`. Tag a test
`no-coverage` to skip it under coverage.

## Platforms

Set [`platforms`](../platforms/README.md) on a binary or test to build it for another platform:

```starlark
load("@rules_dx//fsharp:defs.bzl", "fsharp_binary")

fsharp_binary(
    name = "server",
    srcs = ["Program.fs"],
    deps = ["@nuget//fsharp.core"],
    platforms = ["linux_arm64"],
)
```

The runtime and the native libraries of your NuGet packages are then the `linux-arm64` ones.

See the [support matrix](https://devhusdk.github.io/rules_dx/docs/support-matrix.html).
