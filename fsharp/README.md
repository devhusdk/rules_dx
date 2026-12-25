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
`# do not sort` line for you. It does not read `.fsproj` files. A file comes
after every sibling it uses:

- a type, exception or nested module that a sibling declares, named plainly
  (`{ b: Item }`) or qualified (`Helper.suffix`);
- a sibling's file-level module (`module Demo.Types`), by `open` or by name;
- a sibling found by `open`, matched by file name.

A file with an `[<EntryPoint>]` function gets its own `fsharp_binary` that
depends on the library of the directory.

A `Name.fsi` signature file goes right before its `Name.fs`. A `.fsi` without
a matching `.fs` fails. When two files need each other, generation stops and
names one edge, for example `A.fs -> B.fs (B)`. Split the directory or list
`srcs` by hand. The `fsharp/tests/fixtures/adopt_fsharp` tree shows a full
run.

### NuGet packages

List your packages in a `paket.dependencies` file. Then:

1. In `MODULE.bazel`, declare the lock that step 2 writes:

   ```starlark
   nuget = use_extension("@rules_dx//csharp:extensions.bzl", "nuget")
   nuget.lock(
       name = "nuget",
       lock = "//:nuget.lock.json",
   )
   use_repo(nuget, "nuget")
   ```

   `@nuget` is a hub: one Bazel repository that holds a target for every
   locked package.
2. Run `dx generate --apply`. It writes `nuget.lock.json` and `paket.lock`
   beside `paket.dependencies`.
3. Depend on a package as `@nuget//<lowercase package id>`. `dx generate`
   adds the package whose id starts the namespace of an `open`.

## Quality

`fantomas` formats, `fsharplint` lints and `fsc` typechecks. None of them runs
until you turn it on in `MODULE.bazel`:

```starlark
dx = use_extension("@rules_dx//core:extensions.bzl", "dx")
dx.tools(
    language = "fsharp",
    format = ["fantomas"],
    lint = ["fsharplint", "typos"],
    typecheck = ["fsc"],
)
```

dx fetches all three, so you install nothing:

```sh
bazel run @rules_dx//dx/launch:dx -- format //app/...
bazel run @rules_dx//dx/launch:dx -- lint //app/...
bazel run @rules_dx//dx/launch:dx -- typecheck //app/...
```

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

## Tests

An `fsharp_test` that runs xUnit v3's console runner and has no `[<Fact>]` or
`[<Theory>]` fails. A filter that matches nothing, or a skipped test, does not.
A test with its own `main` and no xUnit passes when it returns 0.

This check covers xUnit v3 only. An `fsharp_test` on xUnit v2, NUnit or MSTest passes
when it has no test.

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
