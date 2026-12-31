# Fortran

Build, run and test Fortran code with rules_dx.
The [Fortran page](https://devhusdk.github.io/rules_dx/docs/languages/fortran.html) shows setup, every rule and the tools dx runs.

## Dependencies

### Modules

A source can `use` modules from its own target and from its `deps`. Share a
module by giving it its own library:

```python
load("@rules_dx//fortran:defs.bzl", "fortran_library")

fortran_library(
    name = "kinds",
    srcs = ["kinds.f90"],
)

fortran_library(
    name = "units",
    srcs = ["units.f90"],
    deps = [":kinds"],
)
```

`dx generate --apply` writes these for you. Each directory becomes one
`fortran_library`, and each file with a `program` statement a `fortran_binary`,
or a `fortran_test` if its name ends in `_test` or it is in a `test` directory.
An `[[executable]]` in `fpm.toml` stays a binary. Included files go to `hdrs`.

Each `use` and `submodule` resolves to the target or locked package that declares
the module, your own first. If none or several do, the run fails. Choose with:

```starlark
# gazelle:resolve fortran <module> //path/to:target
```

Intrinsic modules need no dependency.

### Locked packages

List git dependencies in `fpm.toml`, as `https://github.com/<owner>/<repo>` URLs
with an optional `tag`, `rev` or `branch` (`dx update` moves branches).
`stdlib = "*"` and `minpack = "*"` work as in fpm. Registry packages need their
git URL and tag, and path dependencies are skipped.

`dx generate --apply` writes `fpm.lock.json`, adds the `@fpm` hub (a Bazel
repository with one target per locked package) to `MODULE.bazel`, and adds
`@fpm//<package>` to the `deps` of targets that `use` its modules.
`dx security` and `dx license` cover these packages.

### System libraries

For `blas`, `hdf5`, `mpi`, `netcdf`, `openmp` and `[build] link` names, say which
target each one is. Put it in the `deps` of your own code. For locked packages:

```python
fpm = use_extension("@rules_dx//fortran:extensions.bzl", "fpm")
fpm.lock(
    name = "fpm",
    libs = {"blas": "//third_party/blas"},
    lock = "//:fpm.lock.json",
)
use_repo(fpm, "fpm")
```

Keys are the names under `fpm_libs` in the lock, and values are a
`fortran_library`, `cc_library` or `cmake_library`. `openmp = "*"` does not turn
OpenMP on: the code runs on one thread.

## Quality

| Command        | Tool                 | Files                               |
| -------------- | -------------------- | ----------------------------------- |
| `dx lint`      | `fortitude`, `typos` | free-form sources: `.f90` and newer |
| `dx typecheck` | `flang`              | every source                        |

To change fortitude's rules, run `dx config override fortitude` and edit the
`.fortitude.toml` it copies to the root. See
[configs you copy](../docs/cli/commands/config.md#configs-you-copy).

Builds are strict: `-fimplicit-none -fimplicit-none-ext -std=f2018 -pedantic
-Werror`. Silence one warning with `copts = ["-Wno-<name>"]`, using Flang's name
(gfortran's names and flags such as `-fcheck` are not accepted), and give the
reason in a comment on the line above.
`warnings_as_errors = False` lets a target build until you have fixed them. Locked
packages build without these flags.

### Run or turn off one check

`dx lint //app:solver` checks one target. Tag it `no-format`, `no-lint` or
`no-typecheck` to turn a check off. The target names `<name>.format`,
`<name>.lint` and `<name>.typecheck` are reserved.

## Fuzz

`fortran_fuzz_test` is a libFuzzer target for [`dx fuzz`](https://github.com/devhusdk/rules_dx/blob/main/docs/cli/commands/fuzz.md), on Linux and macOS.
Export `LLVMFuzzerTestOneInput` with `bind(c)`.

## Debug symbols

`bazel build //pkg:app.debug_symbols` gives you the binary to ship and its debug
symbols in separate files. Use `copts = ["-g"]` and
`features = ["-strip_debug_symbols"]`. See
[Debug symbols](../cc/README.md#debug-symbols).

## API docs

`dx docs` documents every `fortran_library` with sources, using FORD on the
public modules, types and procedures. For one:

```sh
bazel build :units.docs
```

`docs_package` sets the package name (default: the library name).

## Toolchain

Build for another platform with `--platforms`. Linux builds for the other Linux
architecture, macOS builds for both, and Windows builds for the other Windows
architecture.

### C interop

A `fortran_library` can depend on a `cc_library`, and C and C++ rules can depend
on it. Use `bind(c)` on both sides: an `interface` in Fortran to call C, a
routine to be called from C.

### Executable stack

If a Linux link says `requires an executable stack, but -z execstack is not
specified`, some code (such as `json-fortran`) passes an internal procedure that
uses its host's variables. Move it into the module and pass the data as
arguments, or allow it, which makes some attacks easier:

```python
fortran_binary(
    name = "app",
    srcs = ["main.f90"],
    linkopts = ["-Wl,-z,execstack"],
    deps = ["@fpm//json-fortran"],
)
```

## Platforms

See the [support matrix](https://devhusdk.github.io/rules_dx/docs/support-matrix.html).
There is no OpenMP, GPU offload or Wasm support. Coverage of Fortran code runs
on Linux only.
