# OCaml

Build, run and test OCaml code with rules_dx. The
[OCaml page](https://devhusdk.github.io/rules_dx/docs/languages/ocaml.html) lists
setup, every rule and the tools dx runs.

## Dependencies

### Opam packages

List packages in the `depends:` of an `*.opam` file, then:

```sh
dx generate --apply
dx add --apply opam:lwt       # add a package and refresh the lock
dx update --apply             # move to newer versions
```

For `*.opam` files at the root, this writes `*.opam.locked`, `opam.lock.json`
and the `@opam` hub in `MODULE.bazel`. Existing locked versions stay while your
`*.opam` allows them. For files elsewhere, declare the lock:

```starlark
opam = use_extension("@rules_dx//ocaml:extensions.bzl", "opam")
opam.lock(
    name = "opam",
    lock = "//api:opam.lock.json",
)
use_repo(opam, "opam")
```

Depend on packages as `@opam//<package>`, or just use a module and run
`dx generate --apply`. `@opam//lwt` gives you all its libraries, such as `lwt`
and `lwt.unix`.

Packages build with dune (topkg packages too). One that builds another way, such
as with `configure` and `make`, needs `opam.annotation(package, build_file)`; the
error prints the tag to add. Packages using `dune-site` can't load dune plugins
at run time.

#### Packages that need a C library

Bazel builds don't see the C libraries on your machine, so name a `cc_library`
for packages such as `ssl` or `zarith`:

```starlark
bazel_dep(name = "openssl", version = "3.5.8.bcr.6")

opam.native_package(
    cc_libs = {"openssl": "@openssl//:ssl"},
    hub = "opam",
    package = "ssl",
)
```

`hub` is the name of the `opam.lock` tag, and the `cc_libs` keys are the
pkg-config names (often hinted at by a `conf-*` dependency). `zarith` takes
`cc_libs = {"gmp": "@gmp//:gmp"}`; check GMP's license (LGPL 3 or GPL 2) before
you ship it.

### Import a dune project

`dx init --apply` writes an `<name>.opam` for each `(package ...)` in
`dune-project`, when the root has no `*.opam` yet, and locks new versions.
`(pin ...)` sources and `dune.lock` are ignored.

### Lexers

For each `lexer.mll`, `dx generate --apply` adds an `ocaml_lex` rule that writes
`lexer.ml`, and an `ocaml_module` for it.

### Compiler libraries

Add these to `deps` when you need them: `@rules_dx//ocaml:unix`,
`@rules_dx//ocaml:str`, `@rules_dx//ocaml:threads` and
`@rules_dx//ocaml:compiler_libs`.

### Dune libraries

To build a dune package of your own, use `ocaml_dune_library`, and take it in the
`deps` of `ocaml_module` or `ocaml_test`:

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

- `libraries`: archives to expose, each after what it needs, with the folder
  first if it has one (`unix/lwt_unix`).
- `deps`: other `ocaml_dune_library` targets.
- `stubs`: C stubs to link, named like `libraries` (`greet_stubs`).
- `cc_libs`: C libraries, keyed by pkg-config name. Each needs a static version.
  Linux and macOS report pkg-config version 9999; Windows has no pkg-config.

Examples: `ocaml/tests/fixtures/dune_lib` and `dune_cc_libs`.

### Preprocessors

`ocaml_ppx` links ppx libraries into a program that `ppx` runs on a file:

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

`dx generate` writes this from `(preprocess (pps ...))` in a `dune` file. Set
`ppx` yourself for `per_module`, `staged_pps`, `action` or `%{...}` options, and
`ppx_args` for options. For a ppx library of your own, make an `ocaml_binary`
with this `main` and name it in `ppx`. The rules run it as
`ppx <ppx_args> --dump-ast -o out -impl src` (`-intf` for an `.mli`):

```ocaml
module _ = Ppx_shop

let () = Ppxlib.Driver.standalone ()
```

## Generate

`dx generate` writes an `ocaml_test` per `*_test.ml`, an `ocaml_binary` for
`main.ml` and an `ocaml_module` for every other `.ml` file, with `deps` from the
modules they name. For a program in another file, change it to `ocaml_binary` and
`src` to `main`.

With a `dune` file, the stanzas decide: `executable` and `test` stanzas become
binaries and tests, `library` modules stay namespaced (`Shop.Cart`), `ppx`,
`-open` flags and copy rules are followed, and stanzas off in the `dev` profile are skipped. `dune`
files in OCaml syntax are not read. Your own targets stay as they are.

Put `*_test.ml` tests in a `test/` or `tests/` folder. `dx generate` fails on one
elsewhere and names the `git mv` to run, unless a `dune` `test` stanza declares
it.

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

Generate resolves modules from your workspace, the compiler and `opam.lock.json`.
For a module of an `ocaml_dune_library`, add:

```starlark
# gazelle:resolve ocaml Greet //greet
```

When a name such as `Domain` is both yours and the compiler's, list yours in
`deps` or add a `# gazelle:resolve` line.

A target that would clash with a `cc_library` named after its directory gets the
suffix `_ocaml` and `module_name`; if you hit that error, rename your target that
way.

### Sources

Each `.ml` file belongs to one target:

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

`main` defaults to `<name>.ml`. Binaries, tests, benchmarks and fuzz tests also
take module attributes such as `sig`, `ppx`, `opts` and `cc_deps`, plus
`linkopts`.

## Quality

| Command        | Tool              | Notes                                                                                                                         |
| -------------- | ----------------- | ----------------------------------------------------------------------------------------------------------------------------- |
| `dx format`    | `topiary`         | `.ml` and `.mli` only; ignores `.ocamlformat`.                                                                                |
| `dx lint`      | `typos`, `zanuda` | zanuda runs on Linux x86_64 and arm64 and macOS arm64, needs typed trees (no `-no-bin-annot`) and skips files that use a ppx. |
| `dx typecheck` | `ocaml`           | Files that use a ppx are not checked; dx names them.                                                                          |

```sh
dx lint //app:ledger
```

Turn a check off with the tag `no-format`, `no-lint` or `no-typecheck`. Targets
with sources declare `<name>.format`, `<name>.lint` and `<name>.typecheck`, so
don't reuse those names.

Every warning is an error: `+a` minus 4, 40, 42, 44, 45 and 70. zanuda runs every
lint except `exc_failwith`, `mutability_check`, `top_file_license` and the two
`on_offer_*` lints. Turn off one warning on a target with `opts`, such as
`opts = ["-w", "-27"]`. To let all warnings of a target pass, set
`opts = ["-warn-error", "-a"]`. To turn off a toolchain option, set `-no-...` in
`opts`.

## Coverage

`bazel coverage` instruments your `.ml` files with bisect_ppx. For a target with
its own `ppx`, add `bisect_ppx` to the `ocaml_ppx` `libraries` and
`@rules_dx//ocaml:bisect_ppx_rewriter` to its `deps` (only the dep for an
`ocaml_binary`), then set `coverage_ppx = True`. Not on Windows arm64.

## Bench and fuzz

### Benchmarks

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

`dx bench` times each job (10 samples of 1000 `iterations` by default) and
writes ns/iter to `dx-bench.json`. `dx test` runs each once. Benchmarks always
build native code.

### Fuzz tests with Crowbar

```python
load("@rules_dx//ocaml:defs.bzl", "ocaml_fuzz_test")

ocaml_fuzz_test(
    name = "reverse_fuzz_test",
    main = "reverse_fuzz.ml",
    deps = ["@opam//crowbar"],
)
```

Put Crowbar flags such as `-r 5000` or `-s <seed>` in `args`. The target is tagged
`dx-fuzz`. It is not a test, so only `dx fuzz` runs it and it takes no `size` or
`timeout`. `bazel run :<name>_run` fuzzes with fresh seeds until `--time` is up;
a failure is saved as `crash-<hash>` and replays with `--repro`.

## API docs

```sh
bazel build :shapes.docs
```

`dx docs` documents modules, signatures and libraries with odoc on Linux x86_64
and arm64 and macOS arm64. `docs_package` and `docs_config` change what it
records.

## Toolchain

### Native code

Targets build bytecode by default. For native code:

```text
common --@rules_dx//ocaml:emitter=sys
```

Linking uses the rules_dx LLVM toolchain, never your host compiler. Windows
x86_64 also needs the MSVC toolchain for `ml64.exe` (accept its license first),
and its programs need the DLL C runtime. Windows arm64 is bytecode only, without
opam dune packages, `ocaml_dune_library` or benchmarks.

### C stubs

Put C stubs in a `cc_library` next to the OCaml file with the `external`;
`dx generate` writes `cc_deps` (add it yourself if the library is elsewhere,
ambiguous, or the function comes from a macro):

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

OCaml headers need `deps = ["@rules_dx//ocaml:headers"]`, which generate also
writes. Bytecode loads stubs from a shared library. Windows bytecode can't load
`cc_deps`, so build natively there. On Windows each C library needs a static
version.

### Example

[ocaml_app](tests/fixtures/ocaml_app/README.md) shows a multi-package app with
an opam dependency, a lexer and a C stub.

## Platforms

See the [support matrix](https://devhusdk.github.io/rules_dx/docs/support-matrix.html).
