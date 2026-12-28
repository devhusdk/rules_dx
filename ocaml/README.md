# OCaml

This directory helps you build, run and test OCaml code with rules_dx.
The [OCaml page](https://devhusdk.github.io/rules_dx/docs/languages/ocaml.html) shows setup, every rule and the tools dx runs.

## Dependencies

### Opam packages

List the packages you need in the `depends:` of an `*.opam` file. Then:

1. Run `dx generate --apply`. For `*.opam` files at the workspace root it
   writes `*.opam.locked` files with the versions and `opam.lock.json`, and
   adds the lock to `MODULE.bazel`. For files in another directory, first
   declare the lock:

   ```starlark
   opam = use_extension("@rules_dx//ocaml:extensions.bzl", "opam")
   opam.lock(
       name = "opam",
       lock = "//api:opam.lock.json",
   )
   use_repo(opam, "opam")
   ```

   `@opam` is a hub: one Bazel repository that holds a target for every
   locked package.

2. Import a module of the package and run `dx generate --apply`: it finds the
   package in the lock and adds it to `deps`. By hand, depend on a package as
   `@opam//<package>`, for example `@opam//crowbar`.

To add another package and refresh the lock:

```sh
dx add --apply opam:lwt
```

dx chooses the versions with opam, from the packages that the opam repository
had at the commit that rules_dx pins, for the OCaml version that rules_dx
builds with. When `*.opam.locked` files exist, it keeps their versions. It adds
the packages that are missing, moves a version that your `*.opam` file no longer
allows, and drops a package that nothing needs any more. `dx update --apply`
moves them to newer versions. Each version must be in that opam repository.

The lock step keeps one copy of what opam reads from that repository (about
22 MB) for all your projects in `dx/update/opam` of your cache folder:
`~/.cache`, `$XDG_CACHE_HOME`, or `%LOCALAPPDATA%` on Windows. You can delete it
at any time.

The hub has one package per lock entry. Compiler packages, `base-*`
packages and `dune` come from the toolchain and get no package.

How each package builds:

- A package without an `opam.annotation` builds with `ocaml_dune_library` and
  `@rules_dx//ocaml:dune`. `@opam//lwt` gives you every library of the package,
  such as `lwt` and `lwt.unix`, with its C stubs.
- A package that uses topkg instead of dune builds the same way. dx writes its
  dune files from the `META` file and the `*.mllib` files.
- A dune package that depends on a package no `*.opam.locked` file pins
  fails.
- A program that uses `dune-site`, for example through `caqti`, links and runs
  but cannot load dune plugins at run time: the load raises an exception. The
  `sites` of a package are empty unless you set `DUNE_DIR_LOCATIONS`.
- A package that builds another way, such as with `configure` and `make`,
  needs `opam.annotation(package, build_file)`. Without one, a build of the
  package fails and prints the tag to add. The packages that depend on it
  build without it in their `deps`.
- The annotations of the root module apply to every hub. Those of a dependency
  apply only to the hubs it declares.
- An annotation for a package that no lock holds is an error.

#### Packages that need a C library

opam expects the C libraries of packages such as `ssl` on your machine.
Bazel builds don't see those, so name a `cc_library` for each in
`MODULE.bazel`:

```starlark
bazel_dep(name = "openssl", version = "3.5.8.bcr.6")

opam.native_package(
    cc_libs = {"openssl": "@openssl//:ssl"},
    hub = "opam",
    package = "ssl",
)
```

`zarith` needs GMP. rules_dx builds it with dune, not with its `configure`
script:

```starlark
bazel_dep(name = "gmp", version = "6.3.0.bcr.5")

opam.native_package(
    cc_libs = {"gmp": "@gmp//:gmp"},
    hub = "opam",
    package = "zarith",
)
```

- You choose the GMP library. GMP is under the LGPL 3 or the GPL 2, so check
  its terms before you ship a program that links it.
- `hub` is the `name` of the `opam.lock` tag.
- The keys of `cc_libs` are the names the package gives pkg-config. A
  `conf-*` package in its opam file often tells you which library it needs.
  [Dune libraries](#dune-libraries) says how the build finds them.
- Without the tag, the package fails on the first missing header, such as
  `'openssl/crypto.h' file not found`. `zarith` and the packages that depend
  on it fail with the tag to add.
- The package must be in the lock and build with dune. A package with an
  `opam.annotation` gets its C libraries in the BUILD file you wrote.

### Import a dune project

`dx init --apply` writes an `<name>.opam` file for each `(package ...)` of a
`dune-project` when the workspace root has no `*.opam` file yet. It then
writes the lock.

- A package that `(pin ...)` takes from another place comes from the opam
  repository instead. dx names it on stderr.
- dx picks new versions. It does not read a `dune.lock` directory.
- A `dune-project` in another directory gets its `*.opam` files there. Declare
  their lock yourself.
- A `dune-project` without a `(package ...)` lists no packages, so dx has
  nothing to import.
- `dx generate` reads your `dune` files to pick the right target for each `.ml`
  file. See [Generate](#generate).

### Compiler libraries

The compiler comes with libraries you can put in the `deps` of your
modules, or of packages you build by hand:

- `@rules_dx//ocaml:unix`: the `Unix` module.
- `@rules_dx//ocaml:str`: the `Str` module.
- `@rules_dx//ocaml:threads`: the `Thread` and `Event` modules. It
  brings `unix` with it.
- `@rules_dx//ocaml:compiler_libs`: the modules of the compiler itself, such as
  `Parsetree` and `Location`. Dune calls it `compiler-libs.common`. Generate
  adds it for the modules that parse, print and walk source code. For any
  other module of the compiler, list it yourself.

### Dune libraries

`ocaml_dune_library` from `@rules_dx//ocaml:defs.bzl` runs
`dune build -p <package> @install` on a dune workspace. It returns the
package as rules_dx OCaml providers, so `ocaml_module` and `ocaml_test` take it
in `deps`:

```python
load("@rules_dx//ocaml:defs.bzl", "ocaml_dune_library")

ocaml_dune_library(
    name = "greet",
    srcs = glob(["src/*", "*.opam"]) + ["dune-project"],
    dune = "@rules_dx//ocaml:dune",
    libraries = ["greet"],
    package = "greet",
    workspace = "dune-project",
)
```

- `dune` is the dune label, for example `@rules_dx//ocaml:dune`.
- `libraries` names the archives to expose, each after those it needs: `.cma`,
  or `.cmxa` plus `.a` under the native emitter. Put the folder in the
  installed package first if there is one: `unix/lwt_unix`.
- `deps` names other `ocaml_dune_library` targets. Their packages go on
  `OCAMLPATH`.
- `stubs` names the C stubs to link, written like `libraries`: `greet_stubs`
  for `libgreet_stubs.a`, or `dllgreet_stubs.so` in a bytecode program.
- `cc_libs` gives the package the C libraries it needs, see below.

The package is copied to `<name>_ocamlpath/<package>` in findlib layout.
`ocaml/tests/fixtures/dune_lib` is a working example.

If the C stubs of a package need a C library, name it in `cc_libs`. The key is
the name the package gives pkg-config, the value is a `cc_library`:

```python
ocaml_dune_library(
    name = "ssl",
    srcs = glob(["src/**", "*.opam"]) + ["dune-project"],
    cc_libs = {"openssl": "@openssl//:ssl"},
    dune = "@rules_dx//ocaml:dune",
    libraries = ["ssl"],
    package = "ssl",
    stubs = ["ssl_stubs"],
    workspace = "dune-project",
    deps = [
        "@opam//dune-configurator",
        "@rules_dx//ocaml:unix",
    ],
)
```

- The C compiler finds the headers and defines of the library and of everything
  it depends on. The linker finds each of them by its file name: `-lcrypto` for
  `libcrypto.a`.
- On Linux and macOS, pkg-config runs inside the build and knows only the names
  in `cc_libs`. It reports version 9999, so check yourself that the library is
  new enough. Windows has no pkg-config: the package must name its libraries
  another way there.
- Each library needs a static version. Header-only libraries fail.
- Programs and packages that use the package link the C library too. You don't
  repeat it.

`ocaml/tests/fixtures/dune_cc_libs` is a working example.

### Preprocessors

A ppx rewrites a source file before it compiles. `ocaml_ppx` links the ppx
libraries you name into one program, and `ppx` runs that program on a file:

```python
load("@rules_dx//ocaml:defs.bzl", "ocaml_module", "ocaml_ppx")

ocaml_ppx(
    name = "ppx_deriving_show_driver",
    libraries = ["ppx_deriving.show"],
    deps = ["@opam//ppx_deriving"],
)

ocaml_module(
    name = "cart",
    src = "cart.ml",
    ppx = ":ppx_deriving_show_driver",
    deps = ["@opam//ppx_deriving"],
)
```

- `libraries` names the ppx libraries as `(preprocess (pps ...))` in a `dune`
  file does.
- `deps` names the opam packages of those libraries.
- `ppx_args` on the module holds the options for the program.
- The module lists the package in its own `deps` too, because the rewritten code
  can call it.

`dx generate` writes all of this when a `dune` file has `(preprocess (pps ...))`
and `opam.lock.json` holds the packages. It does not read `per_module`,
`staged_pps`, `action`, or options with `%{...}`. Set `ppx` yourself for those.
Generate keeps a `ppx` you wrote.

For a ppx library in your own workspace, write the program yourself. Make an
`ocaml_binary`, name it in `ppx`, and give it this `main`:

```ocaml
module _ = Ppx_shop

let () = Ppxlib.Driver.standalone ()
```

`Ppx_shop` is your library. The first line makes generate add it to `deps`.

## Generate

`dx generate` writes an `ocaml_test` for each `*_test.ml` file, an
`ocaml_binary` for `main.ml`, and an `ocaml_module` for each other `.ml` file.
It writes `deps` from the modules that the `.ml` and `.mli` files name.

A `main.ml` gets an `ocaml_module` instead when there is a `main.mli`, or when
another file in the directory names the module `Main`. For a program in a file
with another name, change its `ocaml_module` into an `ocaml_binary`, and its
`src` into `main`. Generate keeps the `deps` of that target up to date too.

When the directory has a `dune` file, that file decides instead:

- Each name in an `executable` or `executables` stanza gets an `ocaml_binary`,
  and each name in a `test` or `tests` stanza gets an `ocaml_test`.
- The other modules of a stanza get an `ocaml_module`. A file that no stanza
  builds gets no target. A stanza that is off in dune's default profile, `dev`,
  builds nothing: `(enabled_if (= %{profile} benchmark))`.
- A `rule` that copies `greet.v5.ml` to `greet.ml` makes the module `Greet`
  from `greet.v5.ml`. An `enabled_if` on `%{ocaml_version}` picks the file for
  your compiler.
- A `(preprocess (pps ...))` becomes a [preprocessor](#preprocessors).

A dune `library` also keeps its module names apart, as dune does. Code outside
the library writes `Shop.Cart`, so another library can have a `Cart` too:

```starlark
ocaml_module(
    name = "cart",
    src = "cart.ml",
    library = "shop",
)

ocaml_library(
    name = "shop",
    manifest = [":cart"],
    module_name = "shop",
)
```

- Generate adds `library` to each module of the library. In your own targets, it
  is the name of the library that the module belongs to.
- When the library has no `shop.ml`, generate writes the `ocaml_library`. Its
  `module_name` makes the module `Shop`, with one entry for each module in
  `manifest`. When you have a `shop.ml`, that file is the module `Shop`, and
  other code sees only what it names, such as `module Cart = Cart`.
- A library with `(wrapped false)`, a virtual library, and a library in a
  directory with `include_subdirs` keep their plain module names.

A `dune` file written in OCaml syntax is not read. Targets you already have in
the BUILD file stay as they are.

Generate names the `cc_library` for C stubs after its directory. When a new
OCaml target would get the same name, as for `greet.ml` in `greet/`, it gets the
suffix `_ocaml`: `greet_ocaml` with `module_name = "greet"`. Your code still
names it `Greet`.

Generate also writes [`cc_deps`](#c-stubs): it adds the `cc_library` of the same
package whose C sources define the function that an `external` names. Add the
library yourself when it is in another package, when a macro defines the
function, or when two libraries define it. Generate keeps the entries you add.

Generate stops with an error in two cases:

- You add C files to `greet/` when `ocaml_module(name = "greet")` is already in
  the BUILD file. Rename that target to `greet_ocaml` and set
  `module_name = "greet"`.
- A language other than C or C++, such as Ruby, needs the same name. Rename one
  of the files.

Generate finds the `ocaml_module` targets of your workspace, the
`ocaml_signature` targets that no module uses as `sig`, and the libraries of
the compiler. It also finds every public module of each package in
`opam.lock.json`, such as `Lwt_list` from `lwt`. For a module of an
`ocaml_dune_library`, add one line to the BUILD file of the package or of a
parent directory:

```starlark
# gazelle:resolve ocaml Greet //greet
```

`Greet` is the module name and `//greet` the target that provides it.

A name such as `Domain` or `Thread` can be a module of the compiler's libraries
and one of yours. Generate takes yours when it is in the same package, when `deps` already
lists it, or when the file is `domain_test.ml` and only one target provides
`Domain`. Otherwise it takes the compiler's library. To choose your module, add it
to `deps` or write a `# gazelle:resolve` line.

### Sources

Each `.ml` file belongs to one target. A test or a program compiles its own
file and takes other modules in `deps`:

```python
load("@rules_dx//ocaml:defs.bzl", "ocaml_binary", "ocaml_module", "ocaml_test")

ocaml_module(
    name = "greet",
    src = "greet.ml",
    sig = "greet.mli",
)

ocaml_test(
    name = "greet_test",
    deps = [":greet"],
)

ocaml_binary(
    name = "hello",
    main = "main.ml",
    deps = [":greet"],
)
```

- `main` defaults to `<name>.ml`.
- `ocaml_binary`, `ocaml_test`, `ocaml_bench` and `ocaml_fuzz_test` also take
  the compile attributes of `ocaml_module`, such as `sig`, `ppx`, `opts` and
  `cc_deps`.
- `linkopts` holds options for the link.

## Quality

These tools run by default:

| Command        | Tool              | Notes                                                                                                    |
| -------------- | ----------------- | -------------------------------------------------------------------------------------------------------- |
| `dx format`    | `topiary`         | `.ml` and `.mli` only. A `.ocamlformat` file is ignored, and the output differs from ocamlformat.        |
| `dx lint`      | `typos`, `zanuda` | zanuda runs on linux_x86_64, linux_arm64 and macos_arm64 and skips with a note elsewhere.                |
| `dx typecheck` | `ocaml`           | Modules that use a ppx rewriter are not checked. dx prints a note that names each file and its rewriter. |

- `.mll` and `.mly` files are not formatted.
- zanuda reads the typed trees (`.cmt` and `.cmti`) of every target that
  compiles a source. It skips a target compiled with `-no-bin-annot`, and dx
  prints a note that names its files.
- `dx typecheck` replays the compile of each source with
  `-stop-after typing` and writes only to a scratch directory.

### Run or turn off one check

To run one check of one target, name both:

```sh
dx lint //app:ledger
```

Use `dx format` or `dx typecheck` for the other checks.

To turn one check off for a target, add the tag `no-format`, `no-lint` or `no-typecheck`.

Each OCaml target that takes sources also declares its checks as targets: `<name>.format`,
`<name>.lint` and `<name>.typecheck`. These names are reserved. If your `BUILD`
file already has a target with one of them, Bazel stops with an error that the
name is already used. Rename your target, or turn that check off with its tag.

## Quality config

Every OCaml source compiles with the rules_dx warning set, and every warning
is an error.

| Compiler warnings                                                                                                                           | `zanuda`                                                                                                              |
| ------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------- |
| `+a` minus 4 (fragile match), 40 (name out of scope), 42 (disambiguated name), 44 and 45 (`open` shadows a name) and 70 (missing interface) | Every lint except `exc_failwith`, `mutability_check`, `top_file_license`, `on_offer_prologue` and `on_offer_epilogue` |

A target whose `opts` list sets `-w`, `-warn-error` or `-alert` fails to load.
To use your own warning flags, for example on third-party code, set
`warnings_as_errors = False`. To turn off an option that the toolchain sets,
add its `-no` form to `opts`, for example `-no-short-paths`.

## Coverage

`bazel coverage` runs the bisect_ppx instrumenter on your hand-written `.ml`
files.

A target that sets its own `ppx` is left alone. To cover such a target:

1. Add `bisect_ppx` to the `libraries` of the `ocaml_ppx` that `ppx` names, and
   `@rules_dx//ocaml:bisect_ppx_rewriter` to its `deps`. When `ppx` names an
   `ocaml_binary`, add only the dep. Dune builds this library, so it is not
   available on Windows arm64.
2. Set `coverage_ppx = True` on the target.

Under coverage, the macro then adds only `-loc-filename <package>/<file>`
and the `BISECT_RUNTIME` dependency.

## Bench and fuzz

### Benchmarks

`ocaml_bench` builds `main` and runs it as the `dx-bench` test
that `dx bench` runs:

```python
load("@rules_dx//ocaml:defs.bzl", "ocaml_bench")

ocaml_bench(
    name = "sum_bench",
    main = "sum_bench.ml",
)
```

```ocaml
let () = Dx_bench.run [ ("sum", fun () -> ignore (Sys.opaque_identity (1 + 2))) ]
```

`Dx_bench.run` takes a list of named jobs. Under `dx bench`, each job runs
once to warm up, then in 10 timed samples of `iterations` calls (default
1000). Under `dx test`, each job runs once. The results
go to `$TEST_UNDECLARED_OUTPUTS_DIR/dx-bench.json` in ns/iter. A benchmark
always builds native code, whatever the emitter flag says.

### Fuzz tests with Crowbar

`ocaml_fuzz_test` builds `main`, which registers
[Crowbar](https://github.com/stedolan/crowbar) tests into a program that only
`dx fuzz` runs. `dx test` does not run it:

```python
load("@rules_dx//ocaml:defs.bzl", "ocaml_fuzz_test")

ocaml_fuzz_test(
    name = "reverse_fuzz_test",
    main = "reverse_fuzz.ml",
    deps = ["@opam//crowbar"],
)
```

- Put Crowbar flags, such as `-r 5000` or `-s <seed>`, in `args`.
- The target is tagged `dx-fuzz`. It is not a test, so it takes no `size` or
  `timeout`.
- `<name>_run` runs rounds with fresh seeds until `--time` is up. It uses the
  `-r` in `args`, by default 500, and ignores `-s`. A failing seed is written
  to `crash-<hash>` and replays with `--repro`.
- The opam hub builds crowbar, cmdliner and afl-persistent itself. An
  `opam.annotation` for one of them replaces the default.

## API docs

`dx docs` documents every `ocaml_module`, `ocaml_signature` and
`ocaml_library` with the pinned odoc.

- It runs on linux_x86_64, linux_arm64 and macos_arm64. Other platforms
  skip OCaml in `dx docs`.

Build the API reference of one library:

```sh
bazel build :shapes.docs
```

Set these options on the `library` to change it:

- `docs_package` is the package name in the API reference. It defaults to the
  library name.
- `docs_config` is recorded on every symbol as `ocaml.config`. It defaults to
  the odoc version.

## Toolchain

### Native code

By default, OCaml targets build bytecode (`vm`). To build native code with
the pinned `ocamlopt`, pass:

```sh
bazel build //app/... --@rules_dx//ocaml:emitter=sys
```

To always build native code, add this line to `.bazelrc`:

```text
common --@rules_dx//ocaml:emitter=sys
```

`ocaml_binary` and `ocaml_test` then run the native executable directly.

Windows arm64 builds bytecode only, because OCaml 5.5 has no native-code
backend for it. Targets built with `emitter=sys`, `ocaml_bench`,
`ocaml_dune_library` and opam packages that build with dune are incompatible
there. The pinned `opam` there is the x86_64 program, which Windows runs under
emulation.

`ocamlopt` assembles and links with the rules_dx LLVM C toolchain (clang,
LLD, `llvm-ar`), the same one `cc_library` uses. No host `as`, `cc` or `ld`
runs, and the conda wrapper scripts see only rules_dx tools on `PATH`.

On Windows x86_64, `ocamlopt` writes assembly that only Microsoft's `ml64.exe`
reads. It comes with the MSVC toolchain, so accept that licence first.
`lld-link` does the linking. OCaml's runtime always uses the DLL C runtime, so
the programs need it too, also in a build with `static_link_msvcrt`.

### C stubs

Put C stubs in a `cc_library` next to the OCaml file that declares the
`external`. `dx generate` then writes `cc_deps`:

```python
load("@rules_dx//cc:defs.bzl", "cc_library")
load("@rules_dx//ocaml:defs.bzl", "ocaml_module")

cc_library(
    name = "stub",
    srcs = ["stub.c"],
    hdrs = ["stub.h"],
)

ocaml_module(
    name = "binding",
    src = "binding.ml",
    cc_deps = [":stub"],
)
```

A stub that includes a header of the OCaml runtime, such as
`<caml/mlvalues.h>`, needs `deps = ["@rules_dx//ocaml:headers"]`. `dx generate`
writes that too.

A stub whose symbol is not reachable through `cc_deps` fails at link time.

Bytecode, the default, links the stubs into a shared library next to the
program, and `ocamlrun` loads it. An `external` with `[@unboxed]` or
`[@untagged]` names two C functions, and bytecode calls the first one. Windows
bytecode cannot load `cc_deps`, so build such a program natively there:

```sh
bazel test //app:binding_test --@rules_dx//ocaml:emitter=sys
```

On Windows, every C library behind `cc_deps` must have a static version. A
`cc_library` has one; a `cc_import` with only a DLL fails.

### Example

[ocaml_app](tests/fixtures/ocaml_app/README.md) is a multi-package app with
a pinned `Astring` dependency, an ocaml_lex lexer and a C stub that only the
native cell builds.

## Platforms

The [support matrix](https://devhusdk.github.io/rules_dx/docs/support-matrix.html) lists the platforms. On other
platforms, OCaml targets are incompatible.
