# C#

This directory helps you build, run and test C# code with rules_dx.
The [C# page](https://devhusdk.github.io/rules_dx/docs/languages/csharp.html) shows setup, every rule and the tools dx runs.

## Dependencies

### NuGet packages

List your packages in `Directory.Packages.props`, NuGet's file for package
versions:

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
the label `@nuget//<lowercase package id>`.

`dx init` also lists the `PackageDownload` items of your projects. A .NET tool or
targeting pack among them is locked on its own, without dependencies.

To add another package and refresh the lock:

```sh
dx add --apply nuget:Serilog
```

If two projects need different versions of one package, give one of them its
own directory with its own `Directory.Packages.props`. Declare its lock with a
second `nuget.lock` tag, named after the directory: `nuget_legacy` for
`legacy/`. Code uses the nearest `Directory.Packages.props` at or above it.

`csharp_proto_library` needs Google.Protobuf. List it as shown above and put
`@nuget//google.protobuf` in `deps`.

## Null checks

Every `csharp_*` target compiles with nullable reference types on: the
compiler warns where a value that can be null goes to a place that does not
allow null, and by default a warning fails the build. Write `string?` for a
string that may be null.

To turn this off for one target, set `nullable = "disable"` on it.

## XML documentation file

A `csharp_*` target writes no XML documentation file, so a mistake in a `///`
comment does not stop the build. `dx check` still reports the mistake, and
`dx docs` fails on it. `dx docs` needs no XML file. To ship one with your
assembly, set `generate_documentation_file = True` on the target. The build then
fails on a comment that is not valid XML.

`dx init --apply` sets it for a project with `GenerateDocumentationFile` or
`DocumentationFile` in its `.csproj`.

## Generate

`dx generate` writes `csharp_library`, `csharp_binary` and `csharp_test`
targets from your `.cs` files and their `using` directives. A file with a
`Main` method or top-level statements gets its own `csharp_binary` that
depends on the library of its folder. The library lists the binary and its
tests in `internals_visible_to`, so they can use its `internal` types. A
`using` of a namespace that a local library declares resolves to that library.
When several declare it, the one inside the project, or inside a project it
references, wins. When none is there, the package that provides it wins.
Any other namespace resolves to the package in `nuget.lock.json` whose name, or
whose assembly name, starts it, so `Newtonsoft.Json.Linq` resolves to
`newtonsoft.json`. When no name fits, it resolves to the package that declares
the namespace. A version at the end of a package name does not count, so
`Xunit` resolves to `xunit.v3`. A target that lists packages of another major
version, such as `xunit.assert`, keeps those.

A folder with a `.csproj` file gets one library, as in MSBuild: the sources in
its subfolders join it. A subfolder with its own project or `BUILD.bazel` file
keeps its own targets, and `bin` and `obj` are left out. A folder that is in no
project gets a library of its own.

When a source of the project has a test method, such as one with `[Test]`,
`[Fact]` or `[TestMethod]`, the whole project becomes one `csharp_test` in place
of the library. It keeps the settings of the library, such as `defines`. Sources
that a `csharp_test` of yours lists stay in that target.

Some packages only add extension methods to a namespace of .NET, such as
`Microsoft.Extensions.DependencyInjection`, so no `using` names them. When dx
first writes the target of a project, it adds the packages in the
`PackageReference` items of the `.csproj` whose namespaces the code uses. Add a
later one to `deps` yourself.

A project with `Sdk="Microsoft.NET.Sdk.Web"`, or code that uses a
`Microsoft.AspNetCore` namespace that no package provides, gets
`framework_references = ["Microsoft.AspNetCore.App"]`. A `GlobalUsings.cs` file
with only `global using` lines goes to every target of the project.

The compiler does not read the `ImplicitUsings` setting and the `<Using>` items
of a `.csproj`. They go in a `GlobalUsings.cs` file in the folder of the
project. `dx init --apply` writes it when it imports the project. For a later
project, write it yourself:

```csharp
global using System;
global using System.Collections.Generic;
global using Xunit;
```

The F# core namespaces, such as `Microsoft.FSharp.Core`, resolve to
`fsharp.core`. A `using System.…` inside an `#if` that matches nothing is
skipped, because the framework or an old target framework provides it.

A target can use every package that its packages depend on, so list `xunit.v3`
and not the packages behind it. A library in `deps` does not pass its own
packages on: list each one that your code uses.

The `csharp/tests/fixtures/adopt_csharp` tree shows a full run.

## Content files

List files that the program reads beside its assembly, such as
`appsettings.json`, in `content_files`:

```starlark
csharp_binary(
    name = "shop",
    srcs = ["Program.cs"],
    content_files = ["appsettings.json"],
    framework_references = ["Microsoft.AspNetCore.App"],
)
```

`bazel run` then sets `DOTNET_CONTENTROOT` to the folder of the assembly, so
ASP.NET finds them. Set `DOTNET_CONTENTROOT` in `env` to use another folder.

## Quality

`csharpier` formats, `roslyn` and `typos` lint and `csc` typechecks C# by
default. dx fetches all of them, so you install nothing:

```sh
dx format //app/...
dx lint //app/...
dx typecheck //app/...
```

To drop a tool, name it with a `-` in `MODULE.bazel`:

```starlark
dx = use_extension("@rules_dx//core:extensions.bzl", "dx")
dx.tools(language = "csharp", format = ["-csharpier"])
```

The [config reference](../docs/cli/commands/config.md#dxtools) covers
`dx.tools`.

`csharpier` reads your `.csharpierrc` when it is in the root of the workspace.
See [Configs of csharpier, latexindent and prettier](../docs/cli/commands/config.md#configs-of-csharpier-latexindent-and-prettier).

`roslyn` analyzes every framework in a `target_frameworks` list, for the host
runtime only. A finding that only some frameworks report ends with those
frameworks, such as `[net8.0]`. When `target_frameworks` is a `select()`,
only the framework it resolves to is analyzed.

`roslyn` reads a `.globalconfig` bound with `dx_tool_config(tool = "roslyn")`. Name it
`.globalconfig` and put it at the root: the C# Dev Kit picks it up by that
name, so your editor and `dx` report the same findings. Start from
`core/quality/configs/roslyn/config.globalconfig`.

`csc` reports only compiler diagnostics (`CS*`), from the same per-framework
compile that `roslyn` uses, so no extra compile runs. Analyzer findings come
from `roslyn`. See the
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

Each C# target also declares its checks as targets: `<name>.format`, `<name>.lint` and
`<name>.typecheck`. These names are reserved. If your `BUILD` file already has a
target with one of them, Bazel stops with an error that the name is already used.
Rename your target, or turn that check off with its tag.

## Tests

A file whose name ends in `Test` or `Tests`, such as `ParserTests.cs`, or that has a
test attribute, such as `[Fact]`, gets its own `csharp_test`. `dx generate` sets its `runner`, which starts the tests, and adds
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

A test with its own `Main` method starts itself and sets no `runner`, as does a
test of MSTest. When a file uses both NUnit and xUnit
and your lock has both packages, choose the `runner` yourself. `dx generate` then
adds its package.

A `csharp_test` that runs xUnit v2, xUnit v3 or NUnit and contains no test fails.
So does one that runs MSTest: its own runner reports this. A filter that matches
nothing does not fail an xUnit or NUnit test. A skipped test counts as a test.
A test with its own `main` that runs no framework passes when it returns 0.

### Test an ASP.NET Core app

A test that starts your app with `WebApplicationFactory<Program>` reads two
things that `dotnet test` puts in place: the `.deps.json` file of the app, and
the folder with its `appsettings.json`. Set both in the `BUILD.bazel` file of the
test. For an app `//src/Shop.Api:Program` with `out = "Shop.Api"`:

```starlark
filegroup(
    name = "api_deps_json",
    srcs = ["//src/Shop.Api:Program"],
    output_group = "deps_json",
)

csharp_test(
    name = "Shop_Api_Tests",
    srcs = ["ApiTests.cs"],
    content_files = [":api_deps_json"],
    env = {"ASPNETCORE_TEST_CONTENTROOT_SHOP_API": "."},
    framework_references = ["Microsoft.AspNetCore.App"],
    runner = "xunit_v2",
    deps = [
        "//src/Shop.Api:Program",  # keep
        "@nuget//microsoft.aspnetcore.mvc.testing",
        "@nuget//xunit",
        "@nuget//xunit.runner.utility",
    ],
)
```

The name of the variable ends in the assembly name of the app, in capitals and
with `_` for each `.`. Give the app `visibility = ["//visibility:public"]`, or
name the package of the test there.

An app that uses `Microsoft.AspNetCore.OpenApi`, as `dotnet new webapi` makes it,
also needs this line, or the build fails with `CS9137`:

```starlark
interceptors_namespaces = ["Microsoft.AspNetCore.OpenApi.Generated"],
```

## Coverage

`bazel coverage` and `dx coverage` run C# tests under coverlet and write LCOV.
They cover the first-party assemblies that match `--instrumentation_filter`.
The test assembly counts only with `--instrument_test_targets`. Tag a test
`no-coverage` to skip it under coverage.

## Platforms

Set [`platforms`](../platforms/README.md) on a binary or test to build it for another platform:

```starlark
load("@rules_dx//csharp:defs.bzl", "csharp_binary")

csharp_binary(
    name = "server",
    srcs = ["Program.cs"],
    platforms = ["linux_arm64"],
)
```

The runtime and the native libraries of your NuGet packages are then the `linux-arm64` ones.

See the [support matrix](https://devhusdk.github.io/rules_dx/docs/support-matrix.html).
