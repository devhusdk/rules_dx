# Julia

This directory helps you build, run and test Julia code with rules_dx.
The [Julia page](https://devhusdk.github.io/rules_dx/docs/languages/julia.html) shows setup, every rule and the tools dx runs.

## Dependencies

### Packages

1. List your packages in the `[deps]` of a `Project.toml`. Beside it, create an
   empty `Manifest.toml` and a `Manifest.bazel.json` that holds `{}`.
2. Add the resolver to the `BUILD.bazel` file in the same directory. The value
   in `manifests` is the minor version of the Julia that rules_dx runs:

   ```python
   load("@rules_dx//julia:defs.bzl", "julia_pkg_resolve", "julia_pkg_resolve_test")

   julia_pkg_resolve(
       name = "resolve",
       manifest_bazel_json = "Manifest.bazel.json",
       manifests = {"Manifest.toml": "1.13"},
       project_toml = "Project.toml",
   )

   julia_pkg_resolve_test(
       name = "resolve_test",
       resolver = ":resolve",
   )
   ```

3. Run `bazel run //:resolve`. It writes both manifests. Run it again after you
   change `Project.toml`. `resolve_test` fails when the manifests are out of date.
4. Load the packages in `MODULE.bazel`:

   ```python
   julia = use_extension("@rules_dx//julia:extensions.bzl", "julia")
   julia.from_manifest(
       name = "julia",
       lockfile = "//:Manifest.bazel.json",
   )
   use_repo(julia, "julia")
   ```

5. Depend on a package as `@julia//:<Name>`.

Add `platforms = ["x86_64-linux", "aarch64-macos"]` to fetch artifacts only for those `<arch>-<os>` pairs. On other platforms a package that needs a non-lazy artifact is incompatible.

A package precompiles without the extensions of its dependencies, unless it fails without them. So a constant such as `const X = Foo.has(1)` keeps the value that `Foo` gives without its extension. Call `Foo.has(1)` in a function instead.

Precompiling a package fails with `--spawn_strategy=local`. See
[Builds without a sandbox](../docs/bazel-for-dx-users.md#builds-without-a-sandbox).

## Generate

`dx generate` reads `Project.toml` and the nearest `Manifest.bazel.json`
at or above it.

- A `Project.toml` with a `name` and a `src/<name>.jl` gets a
  `julia_library` named `<name>` from `src/**/*.jl` and the package extensions
  in `ext/**/*.jl`. `Project.toml` becomes `data`, and `[deps]` become
  dependencies.
- When `test/runtests.jl` exists, it also gets a `julia_test` named
  `<name>_test`.
- It leaves a `Project.toml` without a `name` alone.
- A `.jl` file that uses `@main`, or that compares `PROGRAM_FILE` with
  `@__FILE__`, gets a `julia_binary` named `<file>_bin`. The files it includes
  from the same folder join its `srcs`.
- It ignores `[weakdeps]`.
- A package that the `Manifest.bazel.json` lists resolves to
  `@julia//:<Name>`. Gazelle reads the manifest and the hub name from the
  `from_manifest` tag in `MODULE.bazel`, so both can have another name.

A `julia_test` that loads `Test` and runs no `@test` fails. This also happens
when only a dependency loads `Test`; add one `@test` to the script to fix it.
A test that runs on a Distributed worker counts when the worker returns its
result or test set. When it returns `nothing`, the target has no tests. A
script that does not load `Test` is one test: its exit code.

## Standalone binaries

`julia_standalone_binary` compiles a package and its dependencies into a system
image, so the program starts without compiling anything. The package defines
`julia_main()::Cint`:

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

Run it with `bazel run //:hello`.

On a Linux build machine this rule, and `julia_sysimage` from `rules_julia`,
need a C++ toolchain: Bazel compiles a small C library that keeps the memory use
of the image build low. The dx preset gives you one. With
`--@rules_dx//config:toolchains=false`, install a C++ compiler or
[register your own toolchain](../docs/own-cc-toolchain.md). Without one, the
build stops with `No matching toolchains found` for
`@@rules_cc+//cc:toolchain_type`.

## Quality

`julia_binary` and `julia_test` run with `--depwarn=error` and
`--warn-overwrite=yes`, so a deprecated call throws, and a program that
redefines a method exits with 1. Set `warnings_as_errors = False` on one target
to drop both, or turn them off for the whole build in `.bazelrc`:

```text
common --@rules_dx//config:warnings_as_errors=false
```

`julialint` and `typos` run by default. Turn on the others in `MODULE.bazel`:

```starlark
dx = use_extension("@rules_dx//core:extensions.bzl", "dx")
dx.tools(
    language = "julia",
    format = ["+julia_format"],
    typecheck = ["+jet"],
)
```

| Command        | Tool                                          | Override flag                        |
| -------------- | --------------------------------------------- | ------------------------------------ |
| `dx format`    | JuliaFormatter                                |                                      |
| `dx lint`      | the Julia VS Code linter (JuliaWorkspaces.jl) | `--@rules_dx//config:tool_julialint` |
| `dx typecheck` | JET                                           | `--@rules_dx//config:tool_jet`       |

- The formatter and its packages are fetched only for Julia targets.
- A syntax error is reported with its line and column, and the file is never
  rewritten.
- Lint findings are named `julialint/<code>` at their line and column. The
  linter works offline and reads only the files dx passes.
- JET findings are reported at their line.

The [quality commands page](../docs/cli/commands/quality.md) covers the
flags and family setup.

### Run or turn off one check

To run one check of one target, name both:

```sh
dx lint //app:stats
```

Use `dx format` or `dx typecheck` for the other checks.

To turn one check off for a target, add the tag `no-format`, `no-lint` or `no-typecheck`.

Each Julia target also declares its checks as targets: `<name>.format`, `<name>.lint` and
`<name>.typecheck`. These names are reserved. If your `BUILD` file already has a
target with one of them, Bazel stops with an error that the name is already used.
Rename your target, or turn that check off with its tag.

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

The [support matrix](https://devhusdk.github.io/rules_dx/docs/support-matrix.html) lists the platforms. On
`windows_arm64`, the x64 Julia runs under emulation.

On Linux x86_64 and arm64, Julia runs on a source-built `libjulia-internal`
and `libjulia-codegen`. Consumers download each as a prebuilt release asset,
such as `dx-julia-internal-linux-x86_64.so`, so a Linux target gets them from
any exec host. A source build of either library needs a Linux exec host. With the dx
preset, toolchain resolution fails without one, so a Linux target never falls
back to stock Julia.

macOS and Windows run stock Julia. Two builds of the same package can differ
in bytes there, which costs extra rebuilds. Stock Julia also has a compiler
bug: with nested `GC.@preserve` blocks on one object, code that throws or
otherwise never returns can read freed stack memory.
