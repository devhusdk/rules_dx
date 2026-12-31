# C#

Build, run and test C# code with rules_dx.
The [C# page](https://devhusdk.github.io/rules_dx/docs/languages/csharp.html) shows setup, every rule and the tools dx runs.

## Dependencies

### NuGet packages

List your packages in `Directory.Packages.props`:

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

Then run `dx generate --apply`. It writes `nuget.lock.json`, adds the `@nuget`
hub (a Bazel repository with one target per locked package,
`@nuget//<lowercase package id>`) and fills in your targets' `deps`. A plain
version such as `3.37.1` is a minimum, and `[13.0.3]` allows only that one.

To add a package and refresh the lock:

```sh
dx add --apply nuget:Serilog
```

For two versions of one package, give one project its own directory with its own
`Directory.Packages.props`, and declare a second `nuget.lock` tag named after the
directory, such as `nuget_legacy` for `legacy/`. Code uses the nearest file at or
above it.

`csharp_proto_library` needs `Google.Protobuf` in your packages and in `deps`.
Targets that depend on it get these `deps` too. For gRPC, also list `Grpc.Core.Api` or a package that depends on it, such as
`Grpc.AspNetCore`. `dx generate` then sets `services`, and you get client and
server classes.

## Null checks

Nullable reference types are on, and warnings fail the build. Write `string?`
for a string that may be null, or set `nullable = "disable"` on a target.

## XML documentation file

To ship an XML documentation file, set `generate_documentation_file = True`.
`dx init --apply` sets it for a project with `GenerateDocumentationFile` or
`DocumentationFile`. Without it, a broken `///` comment does not fail the build,
but `dx check` reports it and `dx docs` fails.

## Generate

`dx generate` writes `csharp_library`, `csharp_binary` and `csharp_test` targets
from your `.cs` files, their `using` lines and full names such as
`Newtonsoft.Json.JsonConvert`.

- A program (`OutputType` `Exe` or `WinExe`, or a web project without one)
  becomes one `csharp_binary` named after its folder.
- A folder with a `.csproj` becomes one library or binary that takes in its
  subfolders, as in MSBuild. Subfolders with their own project or `BUILD.bazel`
  stay separate, and `bin` and `obj` are skipped.
- A folder in no project gets its own library, and a file there with `Main` or
  top-level statements gets its own binary. The library exposes its `internal`
  types to the binary and to tests in the same folder.
- A project with a test method (`[Test]`, `[Fact]`, `[TestMethod]`) becomes one
  `csharp_test` instead of a library.

A `using` resolves to a local library that declares the namespace, else to the
package in `nuget.lock.json` whose name matches it. A target can use everything
its packages depend on, so list `xunit.v3`, not the packages behind it. A library
does not pass its packages on: list each one your code uses.

Some packages only add extension methods to a .NET namespace, such as
`Microsoft.Extensions.DependencyInjection`. When dx first writes a project's
target, it adds them from your `PackageReference` items. Add later ones to `deps`
yourself.

A web project (`Sdk="Microsoft.NET.Sdk.Web"`) gets
`framework_references = ["Microsoft.AspNetCore.App"]`.

The compiler ignores `ImplicitUsings` and `<Using>`. Put them in a
`GlobalUsings.cs` in the project folder. `dx init --apply` writes it on import:

```csharp
global using System;
global using System.Collections.Generic;
global using Xunit;
```

The `csharp/tests/fixtures/adopt_csharp` tree shows a full run.

## Content files

List files your program reads next to its assembly, such as `appsettings.json`:

```starlark
csharp_binary(
    name = "shop",
    srcs = ["Program.cs"],
    content_files = ["appsettings.json"],
    framework_references = ["Microsoft.AspNetCore.App"],
)
```

`bazel run` then sets `DOTNET_CONTENTROOT` so ASP.NET finds them. Override it in
`env`.

## Quality

`csharpier` formats, `roslyn` and `typos` lint and `csc` typechecks. dx fetches
them all:

```sh
dx format //app/...
dx lint //app/...
dx typecheck //app/...
```

Drop a tool with a `-` in `MODULE.bazel`
([`dx.tools`](../docs/cli/commands/config.md#dxtools)):

```starlark
dx = use_extension("@rules_dx//core:extensions.bzl", "dx")
dx.tools(language = "csharp", format = ["-csharpier"])
```

- `csharpier` reads a `.csharpierrc` at the workspace root. See
  [configs](../docs/cli/commands/config.md#configs-of-csharpier-latexindent-and-prettier).
- `roslyn` reads a `.globalconfig` bound with `dx_tool_config(tool = "roslyn")`.
  Put it at the root so the C# Dev Kit in your editor reports the same findings.
  Start from `core/quality/configs/roslyn/config.globalconfig`, and see the
  [config table](https://devhusdk.github.io/rules_dx/docs/quality-configs.html#native-files).
- `csc` reports compiler diagnostics (`CS*`). Warnings fail the build. Turn off
  one with `nowarn`, such as `nowarn = ["CS0219"]`. `warnings_as_errors = False`
  lets a target build until you have fixed them.

### Run or turn off one check

`dx lint //app:server` checks one target. Tag it `no-format`, `no-lint` or
`no-typecheck` to turn a check off. The target names `<name>.format`,
`<name>.lint` and `<name>.typecheck` are reserved.

## Tests

Put tests in a `tests/` or `test/` folder, or in a project named `*.Tests` or `*.Test`:

```text
greeter/Greeter.csproj
greeter/Greeter.cs
greeter.Tests/greeter.Tests.csproj
greeter.Tests/GreeterTest.cs
```

`dx generate` fails on a test next to other code and names the `git mv` to run.
A `tests/` folder inside a project is still part of that project, so use a
sibling `*.Tests` project there. To test `internal` types, add the test's target
name, such as `greeter.Tests`, to the library's `internals_visible_to`.

Outside a project, a file that ends in `Test` or `Tests`, or has a test
attribute, gets its own `csharp_test`. `dx generate` sets `runner` and adds its
package when your lock has it:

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

MSTest tests, and tests with their own `Main`, need no `runner`. If one file uses
both NUnit and xUnit, choose the `runner` yourself. A test that contains no tests
fails.

### Test an ASP.NET Core app

For `WebApplicationFactory<Program>`, add a `ProjectReference` to the app in the
`.csproj` of your `*.Tests` project, then run `dx generate --apply` and `dx test`. The test also
reads the app's [`content_files`](#content-files).

## Bench and fuzz

`csharp_bench` builds a benchmark for [`dx bench`](https://github.com/devhusdk/rules_dx/blob/main/docs/cli/commands/bench.md). `csharp_fuzz_test` is a SharpFuzz
target for [`dx fuzz`](https://github.com/devhusdk/rules_dx/blob/main/docs/cli/commands/fuzz.md) that calls `Fuzzer.LibFuzzer.Run`. It instruments the
libraries in `deps` (not NuGet packages) and runs on Linux and macOS.

## Coverage

`dx coverage` and `bazel coverage` write LCOV for your own assemblies that match
`--instrumentation_filter`. Tag a test `no-coverage` to skip it.

## Platforms

Set [`platforms`](../platforms/README.md) to build for another platform. The
runtime and native NuGet libraries follow:

```starlark
load("@rules_dx//csharp:defs.bzl", "csharp_binary")

csharp_binary(
    name = "server",
    srcs = ["Program.cs"],
    platforms = ["linux_arm64"],
)
```

See the [support matrix](https://devhusdk.github.io/rules_dx/docs/support-matrix.html).
