# Julia

This directory helps you build, run and test Julia code with rules_dx.

Load its rules in a `BUILD.bazel` file, the file that declares what Bazel
builds, from `@rules_dx//julia:defs.bzl`.
`extensions.bzl` holds the module extension: the part you call from
`MODULE.bazel` to set up toolchains and dependencies.
The tests live in `tests/`. The [Julia page](https://devhusdk.github.io/rules_dx/docs/languages/julia.html) shows
setup, every rule and the tools dx runs.

Run the Julia tests from a rules_dx checkout:

```sh
dx test //julia/...
```

## Dependencies

### Packages

Pin your packages in a `Manifest.bazel.json` and load it in `MODULE.bazel`:

```python
julia = use_extension("@rules_dx//julia:extensions.bzl", "julia")
julia.from_manifest(
    name = "app_pkgs",
    lockfile = "//:Manifest.bazel.json",
)
use_repo(julia, "app_pkgs")
```

Add `platforms = ["x86_64-linux", "aarch64-macos"]` to fetch artifacts only for those `<arch>-<os>` pairs. On other platforms a package that needs a non-lazy artifact is incompatible.

## Generate

`dx generate` reads `Project.toml` only.

- A `Project.toml` with a `name` and a `src/<name>.jl` gets a
  `julia_library` named `<name>` from `src/**/*.jl`. `Project.toml` becomes
  `data`, and `[deps]` become dependencies.
- When `test/runtests.jl` exists, it also gets a `julia_test` named
  `<name>_test`.
- It leaves a `Project.toml` without a `name` alone.
- It never generates a `julia_binary`, and it ignores `ext/` and
  `[weakdeps]`.
- A third-party package needs a `# gazelle:resolve julia` line.

## Quality

`julia_binary` and `julia_test` run with `--depwarn=error` and
`--warn-overwrite=yes`, so a deprecated call throws and a redefined method
warns. Set `warnings_as_errors = False` on one target to drop both, or turn
them off for the whole build in `.bazelrc`:

```text
common --@rules_dx//config:warnings_as_errors=false
```

Select the tools in a `julia` family in `dx.toml`:

```toml
[families.julia]
format = ["julia_format"]
lint = ["julialint"]
typecheck = ["jet"]
```

| Command | Tool | Override flag |
| --- | --- | --- |
| `dx format` | JuliaFormatter 2.2.0 | |
| `dx lint` | the Julia VS Code linter (JuliaWorkspaces.jl 13.5.0) | `--@rules_dx//config:tool_julialint` |
| `dx typecheck` | JET 0.13.1 | `--@rules_dx//config:tool_jet` |

- The formatter and its packages are fetched only for Julia targets.
- A syntax error is reported with its line and column, and the file is never
  rewritten.
- Lint findings are named `julialint/<code>` at their line and column. The
  linter works offline and reads only the files dx passes.
- JET findings are reported at their line.

The [quality commands page](../docs/cli/commands/quality.md) covers the
flags and family setup.

### Package checks

`julia_package_test` loads a library and runs the
[Aqua](https://juliatesting.github.io/Aqua.jl/) and
[ExplicitImports](https://juliatesting.github.io/ExplicitImports.jl/) checks
on it:

```python
load("@rules_dx//julia:defs.bzl", "julia_library", "julia_package_test")

julia_library(
    name = "Stats",
    srcs = ["src/Stats.jl"],
    data = ["Project.toml"],
)

julia_package_test(
    name = "stats_package_test",
    lib = ":Stats",
)
```

The library needs its `Project.toml` in `data`. Set `module` when the library
is not named after its module. The test fails on:

- ambiguous methods and type parameters that no argument binds
- an exported name that is not defined
- a method added to a function and types the package does not own
- a dependency that is never loaded, or that has no `[compat]` entry
- a task or timer that still runs after the package has loaded
- a `using Foo` whose names are used without `using Foo: name`
- an explicit import that is never used
- a name taken from a module that does not own it

## API docs

`dx docs` documents every `julia_library` with no setup. It loads the library
under the pinned Julia, reads the docstrings of the exported and `public`
names through the pinned Documenter.jl 1.20.0, and writes a DocIr shard.

- The library is named after its root module.
- Its dependencies must be `julia_library` targets in the same workspace.
- To name the shard yourself, use `julia_doc_shard(name, lib, module, package)`
  from `@rules_dx//julia:defs.bzl`.

## Platforms

The [support matrix](https://devhusdk.github.io/rules_dx/docs/support-matrix.html) lists the platforms. There is
no Julia build for `windows_arm64`.

On Linux x86_64, Julia runs on a source-built `libjulia-internal` that
consumers download as the prebuilt `dx-julia-internal-linux-x86_64.so`
release asset. With that download, a Linux x86_64 target gets the
source-built library from any exec host. A source build of the library
needs a Linux exec host.
