# Julia

Build, run and test Julia code with rules_dx.
The [Julia page](https://devhusdk.github.io/rules_dx/docs/languages/julia.html) shows setup, every rule and the tools dx runs.

## Dependencies

### Packages

List packages in the `[deps]` of your root `Project.toml` and run
`dx generate --apply`. It writes `Manifest.toml` and `Manifest.bazel.json` and
adds the `@julia` hub (a Bazel repository with a target per locked package) to
`MODULE.bazel`. Depend on a package as `@julia//:<Name>`. Test-only packages under
`[targets]` `test` are locked too.

```sh
dx add --apply julia:JSON
dx update --apply   # move versions later
```

For a `Project.toml` in another directory, declare the hub, then run
`dx generate --apply`:

```python
julia_pkg = use_extension("@rules_dx//julia:extensions.bzl", "julia_pkg")
julia_pkg.from_manifest(
    name = "my_julia_deps",
    lockfile = "//third_party/julia:Manifest.bazel.json",
)
use_repo(julia_pkg, "my_julia_deps")
```

`platforms = ["x86_64-linux", "aarch64-macos"]` fetches artifacts only for those
`<arch>-<os>` pairs.

Packages precompile without their dependencies' extensions unless they fail
without them, so call extension-dependent code inside a function, not in a `const`.

A library finds its own files with `@__DIR__` or `pkgdir(@__MODULE__)`. On
macOS and Windows, and in a `julia_standalone_binary`, use `pkgdir`, which needs
the source in `src/`. List the files in `data`. A file error under a
`use-pkgdir(@__MODULE__)` directory means a `@__DIR__` path was kept from the
build:

```python
julia_library(
    name = "Stats",
    srcs = ["src/Stats.jl"],
    data = ["src/table.csv"],
)
```

```julia
load() = read(joinpath(@__DIR__, "table.csv"), String)
```

Precompiling fails with `--spawn_strategy=local`; see
[Builds without a sandbox](../docs/bazel-for-dx-users.md#builds-without-a-sandbox).

## Generate

`dx generate` reads `Project.toml` and the nearest `Manifest.bazel.json` above it.

- A `Project.toml` with a `name` and `src/<name>.jl` becomes a `julia_library`
  from `src/**/*.jl` and `ext/**/*.jl`. With `test/runtests.jl` you also get a
  `julia_test` named `<name>_test`, with the other `test/` files as `data`.
- A `.jl` file that uses `@main`, or compares `PROGRAM_FILE` with `@__FILE__`,
  gets a `julia_binary` named `<file>_bin`.
- Without a `name`, nothing is generated. `[weakdeps]` are ignored.

A test that loads `Test` (even only through a dependency) and runs no `@test`
fails. A script without `Test` passes or fails by exit code. Ending the process
inside a test set fails, also with `exit(0)`.

## Standalone binaries

`julia_standalone_binary` compiles a package into a system image, so it starts
without compiling. The package defines `julia_main()::Cint`:

```python
load("@rules_dx//julia:defs.bzl", "julia_library", "julia_standalone_binary")

julia_library(
    name = "Hello",
    srcs = ["src/Hello.jl"],
)

julia_standalone_binary(
    name = "hello",
    binary = ":Hello",
)
```

```sh
bazel run //:hello
```

On Linux this needs a C++ toolchain, which the dx preset gives you. With
`--@rules_dx//config:toolchains=false`,
[register your own](../docs/own-cc-toolchain.md) or install a compiler.

## Quality

`julia_binary` and `julia_test` run with `--depwarn=error` and
`--warn-overwrite=yes`. Turn one off with `julia_flags`, such as
`julia_flags = ["--depwarn=no"]`. To drop both, set
`julia_flags = ["--depwarn=no", "--warn-overwrite=no"]`.

| Command        | Tool                                 | Override flag                        |
| -------------- | ------------------------------------ | ------------------------------------ |
| `dx format`    | JuliaFormatter                       |                                      |
| `dx lint`      | the Julia VS Code linter and `typos` | `--@rules_dx//config:tool_julialint` |
| `dx typecheck` | JET                                  | `--@rules_dx//config:tool_jet`       |

To choose lint rules, put a `JuliaLint.toml` at the root
([configs you copy](../docs/cli/commands/config.md#configs-you-copy)). See the
[quality commands page](../docs/cli/commands/quality.md) for flags and setup.

### Run or turn off one check

`dx lint //app:stats` checks one target. Tag it `no-format`, `no-lint` or
`no-typecheck` to turn a check off. The target names `<name>.format`,
`<name>.lint` and `<name>.typecheck` are reserved.

### Package checks

`julia_package_test` runs [Aqua](https://juliatesting.github.io/Aqua.jl/) and
[ExplicitImports](https://juliatesting.github.io/ExplicitImports.jl/) on a
library, which needs `Project.toml` in `data`:

```python
load("@rules_dx//julia:defs.bzl", "julia_library", "julia_package_test")

julia_library(
    name = "Stats",
    srcs = ["src/Stats.jl"],
    data = ["Project.toml"],
)

julia_package_test(
    name = "stats_package_test",
    library = ":Stats",
)
```

Set `module` if the library isn't named after its module.

## Bench

`julia_bench` is a `julia_test` run by [`dx bench`](https://github.com/devhusdk/rules_dx/blob/main/docs/cli/commands/bench.md).
Its `main` calls `DxBench.run_benchmarks(["name" => fn, ...])`.

## API docs

`dx docs` documents every `julia_library` from the docstrings of exported and
`public` names. Its dependencies must be `julia_library` targets in your
workspace. For one:

```sh
bazel build :Shapes.docs
```

Set `docs_module` if the root module isn't the library name, and `docs_package`
for the package name.

## Platforms

See the [support matrix](https://devhusdk.github.io/rules_dx/docs/support-matrix.html).
On Windows arm64 the x64 Julia runs under emulation. Linux uses a patched Julia
that rules_dx downloads; macOS and Windows use stock Julia, which can rebuild more
than needed and has a compiler bug with nested `GC.@preserve` blocks on one object.
