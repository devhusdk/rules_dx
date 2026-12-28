# Dart

Build, run and test Dart code with rules_dx.
The [Dart page](https://devhusdk.github.io/rules_dx/docs/languages/dart.html) shows setup, every rule and the tools dx runs.

## Dependencies

### Pub dependencies

List packages in your root `pubspec.yaml` and run `dx generate --apply`. It
writes `pubspec.lock` and adds the `@pub_deps` hub (a Bazel repository with one
target per locked package) to `MODULE.bazel`.

```sh
dx add --apply pub_deps:http
dx update --apply
```

For a `pubspec.yaml` in another directory, declare the hub yourself, then run
`dx generate --apply` to write its lock:

```python
pub = use_extension("@rules_dx//dart:extensions.bzl", "pub")
pub.from_lock(
    name = "my_pub_deps",
    lock = "//third_party/dart:pubspec.lock",
)
use_repo(pub, "my_pub_deps")
```

Don't name a hub `ext_pub_deps`: rules_dart shares that one across modules.

## Generate

### Gazelle

`dx generate` writes one Bazel package per `pubspec.yaml` folder:

- one `dart_library` named after the package, over `lib/`;
- one `dart_binary` per `bin/*.dart` (files under `bin/src/` join each binary);
- one `dart_test` per `test/**/*_test.dart` (other files under `test/` join each
  test).

Imports resolve to libraries in your repository first, so workspace members and
`path:` packages need no hub entry.

Generation stops with an error when a `package:` import is not in
`dependencies` (tests may use `dev_dependencies`), a package is not in the lock,
a `part` file is missing and no `genrule` in the same BUILD file writes it, a
BUILD file sits below `lib/`, `bin/` or `test/`, or a directive cannot be
parsed. Loose `.dart` files outside a package get no rule. `data`, `defines`,
`tags` and `aspect_hints` are never touched.

## Tests

A `package:test` test that exits before all tests have run fails, even with
`exit(0)`. A test with a plain `main` keeps its exit code.

## Quality

```sh
dx format --apply
dx lint
dx typecheck
```

Format runs `dart format`. Lint and typecheck share one `dart analyze` run:
compile and syntax errors are typecheck findings, and lints, hints, warnings and
TODOs are lint findings. `dx lint --apply` does not rewrite Dart sources.

To configure the analyzer and formatter, edit `analysis_options.yaml` at the
workspace root. `dx config override dart` starts you off with the shipped
config, which turns on the strict language modes and nearly every lint. Without
the file, the shipped config applies.

An `include: package:...` needs that package in `dev_dependencies` and
`pubspec.lock`. `dx generate` then writes this to the root `BUILD.bazel` and uses
it for every target:

```starlark
load("@rules_dx//dart:defs.bzl", "dart_config")

dart_config(
    name = "analysis_options",
    src = "analysis_options.yaml",
    visibility = ["//visibility:public"],
    deps = ["@pub_deps//:lints"],
)
```

To use another config for one target, list its `dart_config` in `aspect_hints`.

### Run or turn off one check

`dx lint //app:greet` checks one target. Tag it `no-format`, `no-lint` or
`no-typecheck` to turn a check off. The target names `<name>.format`,
`<name>.lint` and `<name>.typecheck` are reserved.

## Bench and fuzz

`dart_bench` builds a benchmark for [`dx bench`](https://github.com/devhusdk/rules_dx/blob/main/docs/cli/commands/bench.md). `dart_fuzz_test` is a target for
[`dx fuzz`](https://github.com/devhusdk/rules_dx/blob/main/docs/cli/commands/fuzz.md), on Linux only: define `void fuzzTarget(Uint8List data)` in
`<name>.dart` or the only source.

## API docs

`dx docs` runs `dart doc` on every Dart and `flutter_library` target with a
`lib/` source. For one, `bazel build //path:name.docs`. Set `docs_package` to
change the package name.

## Toolchain

You need no setup to use the pinned SDK. To pick another version:

```python
dart = use_extension("@rules_dx//dart:extensions.bzl", "dart")
dart.toolchain(dart_version = "3.14.3")
```

You can declare more SDKs, each with a `name`:

| Tag               | Declares                                             |
| ----------------- | ---------------------------------------------------- |
| `dart.toolchain`  | A release with checksums that rules_dx knows         |
| `dart.release`    | Another published release. You give its checksums    |
| `dart.custom_sdk` | An SDK in another repository, such as a fork's build |
| `dart.checkout`   | An SDK you built in a dart-lang/sdk checkout         |

Builds use the SDK named `dart`. Choose another with `dart.use_sdk` for every
build, or `--@rules_dx//dart:sdk=next` for one:

```python
dart.toolchain(name = "next", dart_version = "3.14.3")
dart.use_sdk(name = "next")
```

### Examples

- `dart/tests/fixtures/adopt_dart` adopts a pub workspace with `dx generate`.
- `dart/tests/fixtures/dart_app` is a multi-package app with generated sources
  and runfiles data.

## Platforms

Dart builds on Linux x86_64 and arm64, macOS arm64, and Windows x86_64 and
arm64.

### Web

`platforms = ["web"]` builds JavaScript and `["web_wasm32"]` builds
WebAssembly. Write one `dart_binary` for each:

```python
load("@rules_dx//dart:defs.bzl", "dart_binary")

dart_binary(
    name = "app_js",
    main = "main.dart",
    platforms = ["web"],
)

dart_binary(
    name = "app_wasm",
    main = "main.dart",
    platforms = ["web_wasm32"],
)
```

### Cross-compiling

```sh
dx build --platform linux_arm64 //app:cli
```

You can cross-compile `exe` and `aot-snapshot` outputs for Linux. For macOS or
Windows, build on that OS and processor. `dart_test` runs on the host.
