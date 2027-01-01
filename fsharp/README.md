# F#

Build, run and test F# code with rules_dx.
The [F# page](https://devhusdk.github.io/rules_dx/docs/languages/fsharp.html) shows setup, every rule and the tools dx runs.

## Dependencies

### Compile order

F# compiles files in the order of `srcs`. The `# do not sort` line stops
buildifier from reordering them:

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

`dx generate` works out the order from your sources and writes that line. A
`Name.fsi` goes right before its `Name.fs`. If two files need each other, it stops
and names an edge: split the directory or list `srcs` by hand.

A `.fsproj` folder takes in its subfolders. A program (`Exe`, `WinExe` or a web
project) becomes one `fsharp_binary`. Elsewhere, a file with `[<EntryPoint>]` or
only top-level statements gets its own binary. See
`fsharp/tests/fixtures/adopt_fsharp` for a full run.

### NuGet packages

With `.fsproj` files, `dx init --apply` moves their packages into one root
`Directory.Packages.props` ([details](../docs/cli/commands/init.md#net-projects)).
Without them, write it yourself:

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

Run `dx generate --apply`. It writes `nuget.lock.json`, adds the `@nuget` hub (a
Bazel repository with one target per locked package,
`@nuget//<lowercase package id>`) and fills in `deps`. A plain version is a
minimum, and `[13.0.3]` allows only that one.

`dx generate` finds a package from your `open` lines and from full names such as
`Newtonsoft.Json.JsonConvert`. If several locked packages provide that
namespace, add the one you mean to `deps` yourself.

```sh
dx add --apply nuget:Serilog
```

When your lock has `FSharp.Core`, `dx generate` adds it to every F# target.
A web project gets `framework_references = ["Microsoft.AspNetCore.App"]`. List
files such as `appsettings.json` in the binary's `content_files` so ASP.NET finds
them.

For two versions of one package, give one project its own directory with its own
`Directory.Packages.props`, and declare a second `nuget.lock` tag named after the
directory, such as `nuget_legacy` for `legacy/`.

## Quality

`fantomas` formats, `fsharplint` and `typos` lint and `fsc` typechecks. dx
fetches them all:

```sh
dx format //app/...
dx lint //app/...
dx typecheck //app/...
```

Drop a tool with a `-` in `MODULE.bazel`
([`dx.tools`](../docs/cli/commands/config.md#dxtools)):

```starlark
dx = use_extension("@rules_dx//core:extensions.bzl", "dx")
dx.tools(language = "fsharp", format = ["-fantomas"])
```

For your own lint rules, put a `fsharplint.json` at the root
or in the folder it is for
([configs you copy](../docs/cli/commands/config.md#configs-you-copy)).

`fsc` reports compiler `FS` diagnostics, plus FS1182 (unused value), FS3390
(malformed XML doc), FS3559 (inferred `obj`), FS3560 (copy-and-update of every
field) and FS3582 (function shadowing a union case). Warnings fail the build.
Turn off one with `nowarn`, such as `nowarn = ["FS1182"]`. To let all warnings
of a target pass, set `treat_warnings_as_errors = False`. See the
[config table](https://devhusdk.github.io/rules_dx/docs/quality-configs.html#native-files).

### Run or turn off one check

`dx lint //app:server` checks one target. Tag it `no-format`, `no-lint` or
`no-typecheck` to turn a check off. The target names `<name>.format`,
`<name>.lint` and `<name>.typecheck` are reserved.

## Tests

Put tests in a `tests/` or `test/` folder, or in a project named `*.Tests` or `*.Test`.
`dx generate` fails on a test next to other code and names the `git mv` to run.
A `tests/` folder inside a project is still part of that project, so use a
sibling `*.Tests` project there. To test `internal` values, add the test's target
name, such as `greet_test`, to the library's `internals_visible_to`.

A file that ends in `Test` or `Tests`, or has a test attribute, gets its own
`fsharp_test`. So does Expecto code that has `[<Tests>]` or an entry point. `dx generate` sets
`runner` and adds its package when your lock has it:

| `runner`     | Tests    | Package                |
| ------------ | -------- | ---------------------- |
| `"nunit"`    | NUnit    | `NUnitLite`            |
| `"xunit"`    | xUnit v3 | `xunit.v3`             |
| `"xunit_v2"` | xUnit v2 | `xunit.runner.utility` |

If it is missing:

```sh
dx add --apply nuget:NUnitLite <version>
dx generate --apply
```

MSTest tests, and tests with their own `[<EntryPoint>]`, need no `runner`. If one
file uses both NUnit and xUnit, choose the `runner` yourself. A test that
contains no tests fails.

## Bench and fuzz

`fsharp_bench` builds a benchmark for [`dx bench`](https://github.com/devhusdk/rules_dx/blob/main/docs/cli/commands/bench.md). `fsharp_fuzz_test` is a SharpFuzz
target for [`dx fuzz`](https://github.com/devhusdk/rules_dx/blob/main/docs/cli/commands/fuzz.md). It instruments the libraries in `deps` (not NuGet packages)
and runs on Linux and macOS.

## Coverage

`dx coverage` and `bazel coverage` write LCOV for your own assemblies that match
`--instrumentation_filter`. Tag a test `no-coverage` to skip it.

## Platforms

Set [`platforms`](../platforms/README.md) to build for another platform. The
runtime and native NuGet libraries follow:

```starlark
load("@rules_dx//fsharp:defs.bzl", "fsharp_binary")

fsharp_binary(
    name = "server",
    srcs = ["Program.fs"],
    deps = ["@nuget//fsharp.core"],
    platforms = ["linux_arm64"],
)
```

See the [support matrix](https://devhusdk.github.io/rules_dx/docs/support-matrix.html).
