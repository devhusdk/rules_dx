# Fortran

This directory helps you build, run and test Fortran code with rules_dx.
The [Fortran page](https://devhusdk.github.io/rules_dx/docs/languages/fortran.html) shows setup, every rule and the tools dx runs.

## Dependencies

### Modules

A source can `use` modules from the targets in its `deps` and from the other
sources of its own target, in any order. Put a module that other targets use in
its own `fortran_library`, and share it through `deps`:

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

Sources in different packages may share a file name, such as `kinds.f90`.
The intrinsic modules (`iso_fortran_env`, `iso_c_binding`, `ieee_*`) need
no dependency.

`dx generate --apply` writes these targets and their `deps`. The sources of a
directory become one `fortran_library`, each source with a `program` statement
a `fortran_binary`. A program is a `fortran_test` instead if its file name ends
in `_test` or it is in a `test` directory; `test/check.f90` becomes
`//test:check_test`. It stays a `fortran_binary` if the nearest `fpm.toml` lists
it under `[[executable]]`, or if a `fortran_binary` of yours already has it. A
`fortran_test` you already have for it stays too. A file that a source includes from its own directory goes
into `hdrs`. Each `use` and `submodule` statement is matched to the target or
locked package that declares the module. A target of your own wins over a locked package. Outside an
`#if`, the run fails if nothing declares the module, or if several do and none
of them is the target itself or in its `deps`. To choose one, add a directive
to a BUILD file:

```starlark
# gazelle:resolve fortran <module> //path/to:target
```

A target you wrote under a name of your own keeps its sources, and you maintain
its `deps`.

### Locked packages

List git dependencies in `fpm.toml`, for the whole project or for one
`[[test]]`, `[[example]]` or `[[executable]]`. Each one needs a
`https://github.com/<owner>/<repo>` URL. A `tag` or `rev` is used as it is. A
`branch`, or the default branch when you name nothing, is locked to its current
commit, and `dx update` moves it. `stdlib = "*"` and `minpack = "*"` work as
they do in fpm. Path dependencies are skipped. A package of the fpm registry
stops the lock: give it its git URL and tag.

Run `dx generate --apply`. It reads the git dependencies of `fpm.toml` and of
every archive they name, writes `fpm.lock.json` and adds the hub to
`MODULE.bazel`. `@fpm` is a hub: one Bazel repository that holds a target for
every locked package.

The lock also records the modules each package provides, so the same command
adds `@fpm//<package>` to the `deps` of the targets that `use` one.

Each package compiles the Fortran and C sources under the `source-dir` of the
`[library]` table in its `fpm.toml`, `src` by default, and depends on the
packages that file lists. Its `include-dir` and the `macros` and `suffixes` of
its `[preprocess.cpp]` table apply too. Modules in its tests, examples and programs are not
provided. `dx security` and `dx license` list
the locked packages.

### System libraries

fpm takes `blas`, `hdf5`, `mpi`, `netcdf` and `openmp`, and every name under
`link` in `[build]`, from your machine. Here you say which target each one is.
For your own code, put that target in `deps`. For the locked packages, name it
in `MODULE.bazel`:

```python
fpm = use_extension("@rules_dx//fortran:extensions.bzl", "fpm")
fpm.lock(
    name = "fpm",
    libs = {"blas": "//third_party/blas"},
    lock = "//:fpm.lock.json",
)
use_repo(fpm, "fpm")
```

Each key is a name that `fpm.lock.json` lists under `fpm_libs`. Each value is a
`fortran_library`, `cc_library` or `cmake_library`. Every locked package that
needs the name then gets the library. A name without a target is left out, and
the build fails if a package uses it.

`openmp = "*"` does not turn OpenMP on: `!$omp` lines stay comments, so the code
runs on one thread.

## Quality

The default policy selects these tools for the `fortran` family:

| Command        | Tool                 | Files                               |
| -------------- | -------------------- | ----------------------------------- |
| `dx lint`      | `fortitude`, `typos` | free-form sources: `.f90` and newer |
| `dx typecheck` | `flang`              | every source                        |

- fortitude reads free-form source only, so it does not lint `.f` and `.F`
  files.
- fortitude uses the `.fortitude.toml` or `fortitude.toml` at the workspace root
  instead of the config rules_dx ships. To start from a copy of the shipped
  rules, run `dx config override fortitude`. See
  [configs you copy](../docs/cli/commands/config.md#configs-you-copy).

Fortran targets build with `-fimplicit-none -fimplicit-none-ext -std=f2018
-pedantic -Werror`, so implicit typing, implicit external procedures,
nonstandard extensions and warnings fail the build. `-pedantic` turns on every
usage warning Flang has. Only its warning about allocatable strings passed to
`move_alloc` or another intrinsic is off, because it is about a later standard.
Flang names the warning in each message, and `copts = ["-Wno-<name>"]` turns
that one off. Flang does not take gfortran's warning names, nor
`-fcheck`, `-ffpe-trap`, `-finit-real` and `-fbacktrace`.
Locked fpm packages build without these flags. Set `warnings_as_errors = False`
on one target to drop only `-Werror`.

### Run or turn off one check

To run one check of one target, name both:

```sh
dx lint //app:solver
```

Use `dx format` or `dx typecheck` for the other checks.

To turn one check off for a target, add the tag `no-format`, `no-lint` or `no-typecheck`.

Each Fortran target that takes sources also declares its checks as targets: `<name>.format`,
`<name>.lint` and `<name>.typecheck`. These names are reserved. If your `BUILD`
file already has a target with one of them, Bazel stops with an error that the
name is already used. Rename your target, or turn that check off with its tag.

## Debug symbols

`bazel build //pkg:app.debug_symbols` gives you the `fortran_binary` to ship and its
debug symbols in separate files. Compile with `copts = ["-g"]` and set
`features = ["-strip_debug_symbols"]`. See what each file holds and how to use
it in [Debug symbols](../cc/README.md#debug-symbols).

## API docs

`dx docs` documents every `fortran_library` that lists its own sources, with
no setup. FORD parses the public modules, types and procedures on the pinned
Python toolchain. Nothing is compiled and no host tool runs.

Build the API reference of one library:

```sh
bazel build :units.docs
```

Set this option on the `fortran_library` to change it:

- `docs_package` is the package name in the API reference. It defaults to the
  library name.

## Toolchain

The Fortran runtime, flang-rt, is built from source with the same C++
toolchain as the rest of the build. Binaries and tests link through
`cc_binary` and `cc_test`.

Set `--platforms` to build for another platform. Linux builds for the other
Linux architecture, macOS builds for both, and Windows builds for the other
Windows architecture.

### C interop

A `fortran_library` gives C and C++ rules a `CcInfo`, and it can depend on a
`cc_library`.

- Fortran calling C: declare an `interface` with `bind(c)` and add the
  `cc_library` to `deps`.
- C calling Fortran: write the routine with `bind(c)` and add the
  `fortran_library` to the `deps` of a `cc_binary` or `cc_test`. The runtime
  comes with it.

### Executable stack

On Linux, a link can stop with `requires an executable stack, but -z execstack
is not specified`. It happens when your code or a package, such as
`json-fortran`, passes an internal procedure that uses variables of its host as
an argument. Add the option to each program and test that needs it:

```python
fortran_binary(
    name = "app",
    srcs = ["main.f90"],
    linkopts = ["-Wl,-z,execstack"],
    deps = ["@fpm//json-fortran"],
)
```

The stack of that program can then run code, which makes some attacks easier.
In your own code you can avoid it: move the procedure into the module and pass
its data as arguments.

## Platforms

The [support matrix](https://devhusdk.github.io/rules_dx/docs/support-matrix.html) lists the platforms. OpenMP,
GPU offload and Wasm are not supported. Coverage of Fortran code runs on Linux
only.
