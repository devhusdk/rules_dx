# D

This directory helps you build, run and test D code with rules_dx.
The [D page](https://devhusdk.github.io/rules_dx/docs/languages/d.html) shows setup, every rule and the tools dx runs.

## Dependencies

### DUB packages

List your dependencies in `dub.json`. Is your project described by a `dub.sdl`?
`dx init --apply` writes the `dub.json` from it and keeps the versions of your
`dub.selections.json`. Then:

1. Run `dx generate --apply`. It resolves exact versions from the
   `code.dlang.org` API and writes `dub.lock.json` and `dub.selections.json`
   beside `dub.json`. For a `dub.json` at the root it also adds the `@dub`
   hub to `MODULE.bazel`. A hub is one Bazel repository that holds a target
   for every locked package.
2. Put the package in the `deps` of a `d_library`, `d_binary` or `d_test`,
   as `@dub//<name>`, for example `@dub//silly`. A sub-package `<name>:<sub>`
   is `@dub//<name>.<sub>`, for example `@dub//vibe-d.http`.

How each package builds:

- Its own `dependencies` become its deps.
- `sourcePaths`, `sourceFiles`, `importPaths` and `stringImportPaths` in its
  `dub.json` set the sources and imports.
- Without `sourcePaths`, the `source` and `src` directories are used, without
  the program's main file.
- Without `stringImportPaths`, the `views` directory is used if it exists.
- Only `.d` files are compiled. A `.di` file is there to import.
- Its first configuration that fits your platform and is not a program is used.
  To pick another one, name it in the `subConfigurations` of your `dub.json`,
  as you do for DUB.
- `versions`, `excludedSourceFiles`, `lflags` and the system libraries in
  `libs` are used, for each platform.
- Any other library in `libs`, such as `ssl`, `pq` or `sqlite3`, comes from
  your build. See [C libraries](#c-libraries).
- `dflags`, `buildOptions`, `preBuildCommands`, `preGenerateCommands` and C or
  object files in `sourceFiles` are ignored. A package that needs one of them
  to compile or link fails.

A `path` dependency and a sub-package of your own project are not locked: put
the `d_library` of that directory in `deps`. A `repository` dependency fails. A
package that has a `dub.sdl` instead of a `dub.json` works.

### C libraries

A DUB package such as `openssl` or `d2sqlite3` links a C library that DUB takes
from your machine. Here you say which target it is, in `MODULE.bazel`:

```python
bazel_dep(name = "openssl", version = "3.5.10.bcr.2")
bazel_dep(name = "sqlite3", version = "3.54.1")

dub = use_extension("@rules_dx//d:extensions.bzl", "dub")
dub.lock(
    name = "dub",
    libs = {
        "crypto": "@openssl//:crypto",
        "sqlite3": "@sqlite3//:sqlite3",
        "ssl": "@openssl//:ssl",
    },
    lock = "//:dub.lock.json",
)
use_repo(dub, "dub")
```

Each key is the name after `-l`, which `dub.lock.json` lists under `libs`. Each
value is a `cc_library` or `cmake_library`. Every locked package that links the
name then gets the library. The link fails when a name that your program needs
is missing.

The `openssl` package finds its version with a command that is not run here.
Pick a configuration that names the version. With vibe.d, put this in your
`dub.json`:

```json
"subConfigurations": {"vibe-stream:tls": "openssl-3.0"}
```

## Generate

`dx generate` writes one `d_library` per directory of D modules.

- A module declaration must match the path of its file: `module app.util;`
  belongs in `app/util.d`. Otherwise generation fails.
- Files read with `import("file")` go to `string_srcs`.

Next to a `dub.json`:

- Generation reads the import roots: `importPaths`, else `sourcePaths`,
  else `source` or `src`. It fails when a package's modules need a
  different root.
- With `"targetType": "executable"`, the package of the root that defines
  `main` becomes a `d_binary`.
- An import resolves to the `@dub//<package>` that provides it in
  `dub.lock.json`. When several packages share the first part of their module
  names, as the vibe.d packages do, the longer name decides.

Gazelle reads the lock and the hub name from `dub.lock` in `MODULE.bazel`, so
both can have another name. To override one import, put
`# gazelle:resolve d <module> <label>` in a BUILD file.

## Tests

A `d_test` without a `unittest` block in its `srcs` fails. `unittest` blocks of
the libraries in `deps` do not run and do not count. If the sources have their
own `main` and no `unittest`, the test runs `main` and passes when it returns 0.

## Quality

D targets build with `-w -de`, so warnings and deprecations fail the build.
Set `warnings_as_errors = False` on one target to keep them as warnings, or
turn them off for the whole build in `.bazelrc`:

```text
common --@rules_dx//config:warnings_as_errors=false
```

`-release` and `-boundscheck=off` in `dopts` turn off bounds and contract
checks, so a target that sets them fails to load. Set
`allow_unchecked_dopts = True` on that target to allow them:

```python
d_binary(
    name = "fast",
    srcs = ["fast.d"],
    dopts = ["-O3", "-release"],
    allow_unchecked_dopts = True,
)
```

Packages from the `@dub` hub keep their warnings as warnings.

| Check     | Default tools                   |
| --------- | ------------------------------- |
| Format    | none                            |
| Lint      | `ast_grep`, `dscanner`, `typos` |
| Typecheck | `ldc`                           |

`ldc` typechecks with the D compiler.

### Run or turn off one check

To run one check of one target, name both:

```sh
dx lint //app:greet
```

Use `dx format` or `dx typecheck` for the other checks.

To turn one check off for a target, add the tag `no-format`, `no-lint` or `no-typecheck`.

Each D target that takes sources also declares its checks as targets: `<name>.format`,
`<name>.lint` and `<name>.typecheck`. These names are reserved. If your `BUILD`
file already has a target with one of them, Bazel stops with an error that the
name is already used. Rename your target, or turn that check off with its tag.

## Coverage

`bazel coverage` and `dx coverage` build D libraries and tests with `-cov`.
Each test runs under a small launcher, and the `.lst` files that ldc writes
become LCOV.

- Only sources of targets that match `--instrumentation_filter` are covered.
- The test's own sources count only with `--instrument_test_targets`.
- Tag a test `no-coverage` to skip it.

## API docs

`dx docs` documents every `d_library` in scope with the pinned LDC. Nothing
needs to be installed. `ldc2 -D -X` reads the ddoc comments for the
API reference.

Build the API reference of one library:

```sh
bazel build :geometry.docs
```

Set these options on the `d_library` to change it:

- `docs_package` is the package name in the API reference. It defaults to the
  library name.
- `docs_config` is an extra configuration name recorded on every symbol.

## Platforms

The [support matrix](https://devhusdk.github.io/rules_dx/docs/support-matrix.html) lists the platforms. On
Windows arm64, the x64 LDC runs under emulation.
