# Dart

This directory helps you build, run and test Dart code with rules_dx.
The [Dart page](https://devhusdk.github.io/rules_dx/docs/languages/dart.html) shows setup, every rule and the tools dx runs.

## Dependencies

### Pub dependencies

To use pub packages, list them in `dependencies` or `dev_dependencies` of
your root `pubspec.yaml` and run `dx generate --apply`. It writes
`pubspec.lock` and adds the `@pub_deps` hub to `MODULE.bazel`. A hub is a
Bazel repository that holds one target per locked package.
`dx update --apply` moves the versions later. A pubspec that lists no package
gets no lock and no hub.

To add another package and refresh the lock:

```sh
dx add --apply pub_deps:http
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

Pick any hub name except `ext_pub_deps`. rules_dart shares one pub hub with
that name across modules and allows only one version of each package in it.

## Generate

### Gazelle

`dx generate` writes the Dart rules for each pub package. It makes one Bazel
package per folder that holds a `pubspec.yaml`:

- one `dart_library` named after the pubspec `name`, over every `.dart` file
  under `lib/`;
- one `dart_binary` per `bin/*.dart`, named after the file stem, with `_bin`
  added when that name clashes with the library. Files under `bin/src/` go
  into each binary's `srcs`;
- one `dart_test` per `test/**/*_test.dart`. The other `.dart` files under
  `test/` go into each test's `srcs`.

Gazelle reads the lock and the hub name from the `from_lock` tag in
`MODULE.bazel`, so pub imports resolve to hub targets. Without a tag, it finds
a `pubspec.lock` next to the pubspec or in a parent folder and uses the hub
`pub_deps`. An import resolves to a
library in your repository first, so workspace members and `path:` packages
need no hub entry.

Generation stops with an error, and never guesses a label, when:

- a `package:` import is not in `dependencies` (tests may also use
  `dev_dependencies`);
- a declared package has no direct entry in the lock;
- a `part` file is neither on disk nor an output of a `genrule` in the same
  BUILD file. Write that generator rule by hand;
- a BUILD file sits below `lib/`, `bin/` or `test/`;
- a directive cannot be parsed.

Loose `.dart` files outside a pubspec folder get no rule. Generation never
touches `data`, `defines`, `tags` or `aspect_hints`.

## Tests

A `dart_test` that uses `package:test` fails when it ends the process before
all its tests have run, also with `exit(0)`. A test with a plain `main` keeps
its exit code.

## Quality

Format, lint and typecheck are on by default for Dart:

```sh
dx format --apply
dx lint
dx typecheck
```

`dx format` runs `dart format` from the Dart SDK. It formats each file at the
language version of its package. Bazel fetches the SDK only when it analyzes a
Dart target.

`dx lint` and `dx typecheck` share one `dart analyze` run per target, over its
sources, its transitive Dart sources and its external packages. Typecheck
reports `COMPILE_TIME_ERROR` and `SYNTACTIC_ERROR` diagnostics. Lint reports
`LINT`, `HINT`, `STATIC_WARNING` and `TODO`. Any other type fails the run.
`dx lint --apply` does not rewrite Dart sources.

To configure the analyzer and formatter, edit `analysis_options.yaml` at the
workspace root; `dx generate` binds it to every Dart target. Start it with
`dx config override dart`, which copies the shipped config there. Without the
file, the shipped config applies.

An `include: package:...` needs that package in Bazel. List the package in
`dev_dependencies` and update `pubspec.lock`. `dx generate` then writes a
`dart_config` with the package in `deps` to the root `BUILD.bazel`, and binds it
to every Dart target:

```starlark
load("@rules_dx//dart:defs.bzl", "dart_config")

dart_config(
    name = "analysis_options",
    src = "analysis_options.yaml",
    visibility = ["//visibility:public"],
    deps = ["@pub_deps//:lints"],
)
```

If you do not use `dx generate`, write the target yourself. To use another
config for one target, list its `dart_config` in `aspect_hints`. Format
ignores `deps`. The analyzer checks `analysis_options.yaml` too, so an
include it cannot load or an unknown lint is an error. `dx generate` lists the
file in a `yaml_library`, whose checks read it as YAML. If you do not use
`dx generate`, list it yourself.

### Shipped config

`dx generate` writes the shipped config to `.cache/dx/config/dart/base.yaml`. It
uses the analyzer's own lint names.

| Language modes                                            | Lints                                                                                                                                                                                                                             |
| --------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `strict-casts`, `strict-inference` and `strict-raw-types` | Every lint of the pinned analyzer except pairs the analyzer marks as incompatible, `do_not_use_environment`, `one_member_abstracts` and the Flutter-codebase rules `diagnostic_describe_all_properties` and `flutter_style_todos` |

A test reads the pinned analyzer's lint list, so a lint added by an SDK upgrade
fails until it is enabled or excluded with a reason.

### Run or turn off one check

To run one check of one target, name both:

```sh
dx lint //app:greet
```

Use `dx format` or `dx typecheck` for the other checks.

To turn one check off for a target, add the tag `no-format`, `no-lint` or `no-typecheck`.

Each Dart target that takes sources also declares its checks as targets: `<name>.format`,
`<name>.lint` and `<name>.typecheck`. These names are reserved. If your `BUILD`
file already has a target with one of them, Bazel stops with an error that the
name is already used. Rename your target, or turn that check off with its tag.

## API docs

`dx docs` runs the pinned `dart doc` on every Dart library with a `lib/`
source. It works for `flutter_library` targets too. The docs hold each
symbol's first doc paragraph, not its signature or source location. To build
the docs of one library, run `bazel build //path:name.docs`. The docs use the
Dart package name. Set `docs_package` on the library to use another one.

## Toolchain

rules_dx registers the Dart toolchains, so you need no setup to use the pinned
SDK. To pick another version, add this to `MODULE.bazel`:

```python
dart = use_extension("@rules_dx//dart:extensions.bzl", "dart")
dart.toolchain(dart_version = "3.14.3")
```

You can declare more SDKs beside it. Give each one a `name`:

| Tag               | Declares                                             |
| ----------------- | ---------------------------------------------------- |
| `dart.toolchain`  | A release with checksums that rules_dx knows         |
| `dart.release`    | Another published release. You give its checksums    |
| `dart.custom_sdk` | An SDK in another repository, such as a fork's build |
| `dart.checkout`   | An SDK you built in a dart-lang/sdk checkout         |

Builds use the SDK named `dart`. To use another one for every build, name it
with `dart.use_sdk`:

```python
dart.toolchain(name = "next", dart_version = "3.14.3")
dart.use_sdk(name = "next")
```

To use it for one build, pass `--@rules_dx//dart:sdk=next`. If you name an SDK
that you did not declare, the build fails and lists the names you can use.

### Examples

- `dart/tests/fixtures/adopt_dart` adopts a pub workspace with `dx generate`.
- `dart/tests/fixtures/dart_app` is a multi-package app with a generated
  source file, runfiles data and targets that are meant to fail.

## Platforms

### Platforms

Dart builds on Linux x86_64 and arm64, macOS arm64 and Windows x86_64 and
arm64.

### Web

To compile a program for the browser or Node, set `platforms`:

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

`web` builds JavaScript and `web_wasm32` builds WebAssembly. Write one
`dart_binary` for each.

### Cross-compiling

You can build a program for Linux from another platform. Use `--platform`, or list
the platform in `platforms` on the target:

```sh
dx build --platform linux_arm64 //app:cli
```

`exe` and `aot-snapshot` outputs cross-compile. To build them for macOS or
Windows, use a machine with that OS and processor. `dart_test` runs on the host.
