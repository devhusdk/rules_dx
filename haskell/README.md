# Haskell

Build, run and test Haskell code with rules_dx.
The [Haskell page](https://devhusdk.github.io/rules_dx/docs/languages/haskell.html) shows setup, every rule and the tools dx runs.

## Dependencies

### Lock Hackage dependencies

You need a `cabal.project`, with the `.cabal` files beside it or in the folders
its `packages` field names. Run `dx generate --apply`. It writes
`cabal.project.freeze` and `cabal.lock.json` and adds the lock to `MODULE.bazel`.
For a `cabal.project` below the workspace root, declare the lock yourself first:

```starlark
cabal = use_extension("@rules_dx//haskell:extensions.bzl", "cabal")
cabal.lock(
    name = "hackage",
    lock = "//api:cabal.lock.json",
)
use_repo(cabal, "hackage")
```

`@hackage` is a hub: one Bazel repository with a target for every locked package.
Import a module and `dx generate --apply` adds the package to `deps`. By hand, use
`@hackage//:<package>`, `@hackage//:<package>-exe-<name>` for an executable, or
`@hackage//:<package>:<sub>` for a public sublibrary. When two packages have a
module, `build-depends` of the nearest `.cabal` file decides.

Add a package with:

```sh
dx add --apply hackage:containers
```

`dx add` needs one `.cabal` file beside `cabal.project`. When `packages` names
folders, add it to that folder's `build-depends` and run `dx generate --apply`.

Versions come from the `index-state:` of `cabal.project`, else of
`cabal.project.freeze`, else the newest. `dx update --apply <set>` moves every
package to the newest version `build-depends` allows. `dx update` checks the
lock. The Hackage index (about 145 MB) is cached in `dx/update/cabal` under your
cache folder, and you can delete it.

Cabal flags that differ from a package's default are locked too. `zlib` builds its
own C library unless you set `flags: -bundled-c-zlib` in a `package zlib` stanza.
Packages build with `-O1`. Set `unoptimized = True` on `cabal.lock` to use `-O0`
in `fastbuild`.

### Import a Stack or cabal project

`dx init --apply` writes `cabal.project` for a project with a `stack.yaml`,
`package.yaml` or `.cabal` files. From `stack.yaml` it takes folders, snapshot,
`extra-deps` and `flags`, and freezes the versions Stack chose. It names on stderr
what it can't move, such as `nix` and `docker` settings. If an old package won't
compile with the newer GHC, run `dx update --apply hackage`.

`dx generate --apply` copies `default-extensions` and the `-X` and `-f`
`ghc-options` into `ghcopts`, and adds `-threaded`, `-rtsopts` and
`-with-rtsopts` to binaries. It skips `if` blocks, `-W` and `-O` options, and
`package.yaml` options without a `.cabal` file. It never changes existing
`ghcopts`, and a `haskell_test` you write needs its own. A Warp server needs
`-threaded`, also in a test.

### Package version and `MIN_VERSION`

If your code imports `Paths_<package>`, `dx generate --apply` adds a
`haskell_cabal_paths(name = "app_paths", src = "app.cabal")`. It has `version`,
but no data-file functions.

With `{-# LANGUAGE CPP #-}`, `MIN_VERSION_<package>` works for every package in
`deps`. For your own library, set `package_name` and `version` on it.

A file whose name is not a module name, such as `02.lhs` or `notes.hs`, stays out of the library unless it is a main file. So golden test inputs are not built.

## Tests

`dx generate --apply` writes a `haskell_test` for:

- the `main-is` file of a `test-suite` of type `exitcode-stdio-1.0`, such as
  `test/Main.hs` (target `Main_test`)
- a `*Spec.hs`, `*Test.hs` or `*Tests.hs` file with a `main`

Put these files in a `test/` or `tests/` folder. `dx generate` fails on a test
with a `main` elsewhere and names the `git mv` to run, unless a `test-suite`
names it in `main-is`.

A test file whose pragma is `{-# OPTIONS_GHC -F -pgmF hspec-discover #-}` gets one
`haskell_test` for itself and every `*Spec` module in its folder and below. dx
sets `main_file` and `tools`. Lock `hspec` and `hspec-discover` with your
dependencies, for example through `build-tool-depends`.

To run your own preprocessor, list its executable in `tools` and name it in
`-pgmF`.

A file without a `main` runs only if a test program imports it or `hspec-discover`
finds it; dx tells you when neither does. You can write tests yourself and `dx generate` fills in `deps`:

```starlark
load("@rules_dx//haskell:defs.bzl", "haskell_test")

haskell_test(
    name = "Main_test",
    srcs = ["Main.hs"],
    deps = [
        "//src",
        "@rules_dx//haskell/lib:base",
    ],
)
```

```sh
dx test //test:Main_test
```

## Quality

| Check     | Default tools                          |
| --------- | -------------------------------------- |
| Format    | `ormolu`                               |
| Lint      | `ast_grep`, `hlint`, `typos`, `weeder` |
| Typecheck | `ghc`                                  |

See the [quality commands page](../docs/cli/commands/quality.md) for flags and
setup. `weeder` finds unused code inside one target, and can flag code that only a
Template Haskell splice uses.

`hlint` also bans partial functions such as `head` and `fromJust`, unsafe and
debug modules, and `OPTIONS_GHC` flags that hide warnings or type errors. To turn
a warning off in a file, write why above the pragma.

Targets compile with nearly every GHC warning (`-Weverything` minus the
noisiest), and warnings fail the build. Turn off one on a target with `ghcopts`,
such as `ghcopts = ["-Wno-unused-imports"]`. To let all warnings of a target
pass, set `ghcopts = ["-Wwarn"]`. Style warnings that `-Wall` leaves out, such
as `-Wmissing-import-lists`, are off. Add one to `ghcopts` to turn it on.

### Run or turn off one check

`dx lint //app:parser` checks one target. Tag it `no-format`, `no-lint` or
`no-typecheck` to turn a check off. The target names `<name>.format`,
`<name>.lint` and `<name>.typecheck` are reserved.

## Coverage

`dx coverage` and `bazel coverage` write LCOV with line hits only.

## Bench and fuzz

`haskell_bench` runs [tasty-bench](https://hackage.haskell.org/package/tasty-bench)
benchmarks under `dx bench`. Lock `tasty-bench` like any Hackage package. See the
[bench fixture](https://github.com/devhusdk/rules_dx/blob/main/haskell/tests/fixtures/bench/BUILD.bazel).
There is no `haskell_fuzz_test`.

## API docs

`dx docs` documents every `haskell_library` with Haddock. For one:

```sh
bazel build :geometry.docs
```

Set `docs_package` (default: the library name) or `docs_config` on the library.
A library that needs GHCi libraries, such as Template Haskell with C
dependencies, fails in Haddock.

## Toolchain

GHC and the programs it links need `libgmp.so.10` and `libtinfo.so.6`, which
rules_dx ships. `haskell_binary` and `haskell_test` carry `libgmp.so.10` in their
runfiles, so ship it with any binary you distribute. It is LGPL-3.0-or-later or
GPL-2.0-or-later; `@rules_dx//haskell:licenses` has the texts. On Linux, a program
that loads a `haskell_library` shared library needs
`@rules_dx//haskell:ghc_libraries` in its `data`. The host needs glibc 2.28 or newer.

GHC reads sources as UTF-8 but runs in the `C` locale, so a path with non-ASCII
characters fails. Programs you run use your environment's locale.

[haskell_app](tests/fixtures/haskell_app/README.md) is a multi-package example.

## Platforms

See the [support matrix](https://devhusdk.github.io/rules_dx/docs/support-matrix.html).
On Windows arm64 you get the x64 GHC, so your programs are x64. On other
unsupported platforms, Haskell targets are skipped.
