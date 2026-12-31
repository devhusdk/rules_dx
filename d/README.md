# D

Build, run and test D code with rules_dx.
The [D page](https://devhusdk.github.io/rules_dx/docs/languages/d.html) shows setup, every rule and the tools dx runs.

## Dependencies

### DUB packages

List your dependencies in `dub.json`. With a `dub.sdl`, `dx init --apply` writes
the `dub.json` for you. Then:

1. Run `dx generate --apply`. It writes `dub.lock.json` and
   `dub.selections.json` beside `dub.json`. For a root `dub.json` it also adds
   the `@dub` hub (a Bazel repository with one target per locked package) to
   `MODULE.bazel`.
2. Put packages in the `deps` of your targets, such as `@dub//silly`. A
   sub-package `vibe-d:http` is `@dub//vibe-d.http`.

Packages build from their `dub.json`, `dub.sdl` or `package.json`, as with DUB. To pick another
configuration, name it in your `subConfigurations`. `dflags`, `buildOptions`,
pre-build and pre-generate commands, and C or object files in `sourceFiles` are
ignored, so a package that needs them fails.

Your own `path` dependencies and sub-packages are not locked: add the
`d_library` of that directory to `deps`. `repository` dependencies fail.

### C libraries

For packages that link a C library, such as `openssl` or `d2sqlite3`, name the
target in `MODULE.bazel`:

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

Each key is a name from `libs` in `dub.lock.json`, and each value is a
`cc_library` or `cmake_library`. A missing one fails the link.

`openssl` finds its version with a command that does not run here, so pick a
configuration that names it. With vibe.d:

```json
"subConfigurations": {"vibe-stream:tls": "openssl-3.0"}
```

## Generate

`dx generate` writes one `d_library` per directory of D modules. When the
directories of a `dub.json` import root import each other, it writes one
`d_library` for the whole import root, because Bazel allows no dependency cycle.

- The `module` line must match the file path (`module app.util;` in
  `app/util.d`). A file with `main` can use any name, both as its own
  `d_binary` and in an executable `dub.json` package.
- Files you read with `import("file")` go to `string_srcs`. A file found in a
  `dub.json` `stringImportPaths` folder (`views` by default) also sets
  `string_imports`. A folder outside the sources gets a `string_imports`
  `filegroup`.
- Next to a `dub.json`, import roots come from `importPaths`, `sourcePaths`,
  `source` or `src`, and `"targetType": "executable"` gives a `d_binary`.
  New targets get its `versions`, and `libs` as `linkopts`. `dx generate` names
  `dflags`, `lflags` and platform-specific settings, so you can add them.
- Imports resolve to the `@dub//<package>` that provides them. To override one,
  add `# gazelle:resolve d <module> <label>` to a BUILD file.

## Tests

A `d_test` with no `unittest` block in its `srcs` fails. `unittest` blocks in
`deps` do not run. A test with its own `main` and no `unittest` passes when
`main` returns 0.

## Quality

Warnings fail the build (`-w`). D can't turn off one warning, so fix the code.
`warnings_as_errors = False` lets a target build until you have. Packages from
`@dub` already build that way.

Deprecations print during the build and `dx check` reports the ones in your own
code. LDC cannot limit `-de` to your files, so it would also fail on a
deprecation inside a dependency. To fail the build on every deprecation, add
`dopts = ["-de"]`.

`-release` and `-boundscheck=off` in `dopts` turn off safety checks, so you have
to allow them:

```python
d_binary(
    name = "fast",
    srcs = ["fast.d"],
    dopts = ["-O3", "-release"],
    allow_unchecked_dopts = True,
)
```

`ast_grep`, `dscanner` and `typos` lint D, and `ldc` typechecks it. There is no
formatter.

### Run or turn off one check

`dx lint //app:greet` checks one target. Tag it `no-format`, `no-lint` or
`no-typecheck` to turn a check off. The target names `<name>.format`,
`<name>.lint` and `<name>.typecheck` are reserved.

## Bench and fuzz

`d_bench` builds a benchmark for [`dx bench`](https://github.com/devhusdk/rules_dx/blob/main/docs/cli/commands/bench.md). `d_fuzz_test` is a libFuzzer target
for [`dx fuzz`](https://github.com/devhusdk/rules_dx/blob/main/docs/cli/commands/fuzz.md): export `LLVMFuzzerTestOneInput` from `srcs`.

## Coverage

`dx coverage` and `bazel coverage` build with `-cov` and write LCOV for targets
that match `--instrumentation_filter`. A test's own sources count only with
`--instrument_test_targets`. Tag a test `no-coverage` to skip it.

## API docs

`dx docs` documents every `d_library` from its ddoc comments. For one library:

```sh
bazel build :geometry.docs
```

`docs_package` sets the package name (default: the library name), and
`docs_config` records an extra configuration name on every symbol.

## Platforms

See the [support matrix](https://devhusdk.github.io/rules_dx/docs/support-matrix.html).
On Windows arm64, the x64 LDC runs under emulation.
