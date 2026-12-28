# Haskell

This directory helps you build, run and test Haskell code with rules_dx.
The [Haskell page](https://devhusdk.github.io/rules_dx/docs/languages/haskell.html) shows setup, every rule and the tools dx runs.

## Dependencies

### Lock Hackage dependencies

You need a `cabal.project`, with the `.cabal` files beside it or in the folders
that its `packages` field names. Then:

1. Run `dx generate --apply`. For a `cabal.project` at the workspace root it
   writes `cabal.project.freeze` and `cabal.lock.json`, and adds the lock to
   `MODULE.bazel`. For one in another directory, first declare the lock:

   ```starlark
   cabal = use_extension("@rules_dx//haskell:extensions.bzl", "cabal")
   cabal.lock(
       name = "hackage",
       lock = "//api:cabal.lock.json",
   )
   use_repo(cabal, "hackage")
   ```

   `@hackage` is a hub: one Bazel repository that holds a target for every
   locked package.
   Cabal compiles the packages with `-O1`. For tools that take longer to build
   than to run, set `unoptimized = True` on `cabal.lock`: a `fastbuild` build
   then compiles them with `-O0`.

2. Import a module of the package and run `dx generate --apply`: it finds the
   package in the lock and adds it to `deps`. By hand, depend on
   `@hackage//:<package>` for a library, or on
   `@hackage//:<package>-exe-<name>` for an executable.
   When two locked packages have the module, dx takes the one that
   `build-depends` of the nearest `.cabal` file names.

To add another package and refresh the lock:

```sh
dx add --apply hackage:containers
```

`dx add` needs one `.cabal` file, beside `cabal.project`. When `packages` names
folders, add the package to `build-depends` in the `.cabal` file of the folder
instead, and run `dx generate --apply`. It refreshes the lock too.

dx chooses from the packages that Hackage had at the `index-state:` of
`cabal.project`. Without that line it uses the `index-state:` of
`cabal.project.freeze`, and for the first lock the newest one.
`dx update --apply <set>` drops the versions and the `index-state:` of
`cabal.project.freeze`, so every package moves to the newest version that
`build-depends` allows. An `index-state:` in `cabal.project` still counts.

`dx update` without `--apply` checks the lock. `dx security`, `dx license`
and `dx update` read `cabal.project.freeze`.

The lock step keeps one copy of the Hackage index (about 145 MB) for all your
projects in `dx/update/cabal` of your cache folder: `~/.cache`,
`$XDG_CACHE_HOME`, or `%LOCALAPPDATA%` on Windows. You can delete it at any time.

`cabal.lock.json` lists each package with its version, sdist sha256,
`.cabal` revision and sha256, components, modules and dependencies. A public
sublibrary of another package is recorded as `lib:<sub>`. Depend on it as
`<pkg>:<sub>`; the hub builds it as `<pkg>-lib-<sub>`.

The lock covers every platform that rules_dx has a GHC for, and it is the same
on every host. A package that only some platforms need lists them in
`cabal_platforms`. Dependencies and tools that differ between platforms are in
`cabal_platform_deps` and `cabal_platform_tools`. All platforms use one version
of a package. If the packages cannot be resolved for a platform, `dx generate`
prints the reason and the hub has no targets for that platform.

A flag that you set for a package in `cabal.project`, and one that the solver
chose, is in `cabal_flags` when it differs from the default of the package.
`zlib` builds its own copy of the C library. To change that, set
`flags: -bundled-c-zlib` in a `package zlib` stanza.

The packages that a custom `Setup.hs` needs are in `cabal_setup_deps`.

### Import a Stack or cabal project

`dx init --apply` writes `cabal.project` for a project that has a `stack.yaml`,
a `package.yaml` or `.cabal` files and no `cabal.project` yet:

- From `stack.yaml` it takes the folders, the snapshot, `extra-deps` and
  `flags`. `cabal.project.freeze` then holds the versions that Stack chose.
  When the snapshot is for another GHC series than the one rules_dx builds
  with, a package whose bounds exclude the new GHC gets another version. An old
  package can still fail to compile. Then run `dx update --apply hackage`,
  which moves every package to its newest version.
- For a `package.yaml` without a `.cabal` file it writes the `.cabal` file.
- What it cannot move, such as the `nix` and `docker` settings of Stack, it
  names on stderr.

`dx generate --apply` copies options from the `.cabal` file to `ghcopts` of
each library and binary it writes. It takes the `default-extensions`, and from
`ghc-options` the `-X` and `-f` options, except the `-fwarn-` and `-fno-warn-`
ones. A binary also gets `-threaded`, `-rtsopts` and `-with-rtsopts`:

```starlark
haskell_binary(
    name = "Main",
    srcs = ["Main.hs"],
    ghcopts = [
        "-XOverloadedStrings",
        "-threaded",
    ],
    deps = ["@hackage//:warp"],
)
```

It leaves out options inside an `if` or `else` block, `-W` and `-O` options, and
the options of `package.yaml` when there is no `.cabal` file. Write those you
need in `ghcopts` yourself. It never changes a `ghcopts` that is already there,
so update it by hand, or delete it and generate again, when you change the
`.cabal` file. A `haskell_test` you write needs its own `ghcopts`.

A Warp server needs `-threaded`, also when it runs in a `haskell_test`. Without
it, the server starts but fails every request.

### Use the version of a package

Cabal makes a module `Paths_<package>` for each package. When your code imports
it, `dx generate --apply` adds this target beside the `.cabal` file:

```starlark
haskell_cabal_paths(
    name = "app_paths",
    src = "app.cabal",
)
```

The module has `version`, read from the `.cabal` file. It has no functions for
data files, such as `getDataFileName`.

### Use the `MIN_VERSION` macros

Code with `{-# LANGUAGE CPP #-}` can test the version of a package, such as
`#if MIN_VERSION_base(4,18,0)`. The macros are there for every package in the
`deps` of the target, as in Cabal.

To test the version of your own `haskell_library`, set `package_name` and
`version` on that library, for example `package_name = "slug"` and
`version = "0.1.0.0"`. Then `MIN_VERSION_slug` is there too.

### How Hackage packages build

Each Hackage package becomes one repository. Bazel fetches its sdist by the
lock's sha256 and applies the pinned `.cabal` revision. Nothing is resolved
at fetch time. Libraries build with `haskell_cabal_library` and executables
with `haskell_cabal_binary`. Haddock is off for these packages.

## Tests

`dx generate` does not write a `haskell_test`, so write one yourself for each
test program, in the `BUILD.bazel` file of its directory:

```starlark
load("@rules_dx//haskell:defs.bzl", "haskell_test")

haskell_test(
    name = "slug_test",
    srcs = ["Main.hs"],
    deps = [
        "//src",
        "@rules_dx//haskell/lib:base",
    ],
)
```

- One file in `srcs` has the `main`. The test fails when `main` exits with
  another code than `0`.
- List everything the test imports in `deps`: your own libraries, `base` and
  the other libraries of GHC from `@rules_dx//haskell/lib`, and each Hackage
  package as `@hackage//:<package>`. `dx generate` does not add them.
- For a file with a `main`, such as the `test/Main.hs` of `cabal init`,
  `dx generate --apply` writes a `haskell_binary`. Change that target to a
  `haskell_test` and keep its `deps`. The next run leaves it alone.
- A file named `*Spec.hs`, `*Test.hs` or `*Tests.hs` gets no target until you
  write one.

Then run it:

```sh
dx test //test:slug_test
```

## Quality

| Check     | Default tools                          |
| --------- | -------------------------------------- |
| Format    | `ormolu`                               |
| Lint      | `ast_grep`, `hlint`, `typos`, `weeder` |
| Typecheck | `ghc`                                  |

`ghc` typechecks with `ghc -fno-code`.

`weeder` finds unused code inside one target. The exports of a library's modules
count as used, except those in `hidden_modules`. In a binary or a test the
exports of the main module count as used. `weeder` can't see uses inside a
Template Haskell splice, so it can report code that only a splice uses.

The [quality commands page](../docs/cli/commands/quality.md) covers the
flags and family setup.

### Compiler warnings

`haskell_library`, `haskell_binary` and `haskell_test` compile with the
rules_dx warning set ahead of your `ghcopts`. Warnings fail the build. Set
`warnings_as_errors = False` on a target to allow them.

The warning set passes `-Weverything` and turns off
`-Wimplicit-prelude`, `-Wmissing-safe-haskell-mode`, `-Wunsafe`, `-Wsafe`,
`-Wtrustworthy-safe`, `-Winferred-safe-imports`, `-Wmissed-specialisations`,
`-Wall-missed-specialisations`, `-Wmissing-kind-signatures`,
`-Wmissing-role-annotations`, `-Wprepositive-qualified-module`,
`-Wmissing-local-signatures` and `-Wmonomorphism-restriction`.
`-Wmissing-poly-kind-signatures` stays on. Binaries also turn off
`-Wmissing-export-lists`.

`-Wmisplaced-pragmas` stays a warning after your `ghcopts`
(`-Wwarn=misplaced-pragmas`). GHC 9.12 crashes instead of reporting a
`LANGUAGE` or `OPTIONS_GHC` pragma below the `module` line when that warning
is an error. The build prints the warning, and the `ghc` typecheck reports
it as a finding.

`hlint` runs every hint group the pinned hlint ships except `codeworld`, `testing`, `monomorphic`,
`partial-strict`, `dollar`, `use-lens` and `generalise-for-conciseness`, and
bans the partial functions `head`, `tail`, `init`, `last`, `fromJust`, `!!`,
`read`, `error`, `undefined`, `foldl1`, `foldr1`, `maximum`, `minimum` and
`genericIndex`, the unsafe and debug modules, and the `OPTIONS_GHC` flags that
turn every warning off or turn type errors into warnings. To turn off one
warning in a file, write why above the pragma.

### Run or turn off one check

To run one check of one target, name both:

```sh
dx lint //app:parser
```

Use `dx format` or `dx typecheck` for the other checks.

To turn one check off for a target, add the tag `no-format`, `no-lint` or `no-typecheck`.

Each Haskell target that takes sources also declares its checks as targets: `<name>.format`,
`<name>.lint` and `<name>.typecheck`. These names are reserved. If your `BUILD`
file already has a target with one of them, Bazel stops with an error that the
name is already used. Rename your target, or turn that check off with its tag.

## Coverage

Haskell tests write LCOV under `bazel coverage` and `dx coverage`. The test
and its libraries compile with `-fhpc`, and rules_dx turns the `.tix` and
`.mix` files that hpc writes into line coverage. You get line hits only, no
branch or function coverage.

## Bench and fuzz

`haskell_bench` builds a `haskell_binary` from
[tasty-bench](https://hackage.haskell.org/package/tasty-bench) benchmarks.
It adds a `dx-bench` test named `<name>` that runs the binary with `--csv`
and writes `dx-bench.json` for `dx bench`. Lock `tasty-bench` like any other
Hackage dependency. The [bench fixture](https://github.com/devhusdk/rules_dx/blob/main/haskell/tests/fixtures/bench/BUILD.bazel) is
a working example.

There is no `haskell_fuzz_test`: Haskell has no maintained libFuzzer-style
fuzz harness.

## API docs

`dx docs` documents every `haskell_library` in scope. Nothing needs to be
installed.

- `haddock --hoogle` from the pinned GHC writes the declarations and their
  comments as Hoogle text. The API reference is made from that text.
- Test and binary targets are skipped.
- A library that needs GHCi libraries, such as Template Haskell with C
  dependencies, fails in haddock with haddock's own error.

Build the API reference of one library:

```sh
bazel build :geometry.docs
```

Set these options on the `haskell_library` to change it:

- `docs_package` is the package name in the API reference. It defaults to the
  library name.
- `docs_config` is an extra configuration name recorded on every symbol.

## Toolchain

### Runtime libraries

GHC and the programs it links load two shared libraries that are not part
of glibc. Both come from pinned Debian 10 `amd64` or `arm64` packages and
ship next to GHC, with their license texts in `dx_closure/licenses`:

| Library         | Package          | License                               |
| --------------- | ---------------- | ------------------------------------- |
| `libgmp.so.10`  | `libgmp10` 6.1.2 | LGPL-3.0-or-later OR GPL-2.0-or-later |
| `libtinfo.so.6` | `libtinfo6` 6.1  | X11                                   |

`haskell_binary` and `haskell_test` link GMP dynamically and carry
`libgmp.so.10` in their runfiles, the files Bazel places beside a program
when it runs. Ship `libgmp.so.10` with any binary you distribute.
`@rules_dx//haskell:licenses` has the license texts.

On Linux, a program that loads the shared library of a `haskell_library`
itself needs `@rules_dx//haskell:ghc_files` in its `data`. The library finds
GMP and the GHC libraries there.

The host needs glibc 2.28 or newer.

### Locale

GHC runs in the `C` locale, which every host has, so the build does not
depend on host locale data. GHC reads source files as UTF-8 whatever the
locale, so Unicode source, comments and identifiers compile. GHC prints
its messages in ASCII. A path with non-ASCII characters fails under this
locale.

A program you run, such as a `haskell_test`, uses the locale of the
environment that starts it, not the toolchain's.

### Example

[haskell_app](tests/fixtures/haskell_app/README.md) is a multi-package app
with a pinned Hackage dependency, a generated module, a C foreign call and a
string flag.

## Platforms

The [support matrix](https://devhusdk.github.io/rules_dx/docs/support-matrix.html) lists the platforms. GHC
9.12.5 has no Windows arm64 build. On Windows arm64 you get the x64 GHC, which
Windows runs emulated. The programs you build there are x64 programs, not arm64.

On other platforms, Haskell targets are skipped.
