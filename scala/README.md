# Scala

This directory helps you build, run and test Scala code with rules_dx.

Load its rules in a `BUILD.bazel` file, the file that declares what Bazel
builds, from `@rules_dx//scala:defs.bzl`.
`extensions.bzl` holds the module extension: the part you call from
`MODULE.bazel` to set up toolchains.
The tests live in `tests/`. The [Scala page](../docs/languages/scala.md) shows
setup, every rule and the tools dx runs.

Run the Scala tests from a rules_dx checkout:

```sh
tools/dx test //scala/...
```

## Dependencies

List the artifacts in a rules_jvm_external `maven_install.json` and run
`dx generate --apply`. It writes the targets and their `deps`. Each artifact
is the label `@maven//:<group>_<artifact>`, with dots and dashes turned into
underscores, for example `@maven//:com_google_guava_guava`. See
[generate](https://github.com/devhusdk/rules_dx/blob/main/docs/cli/commands/generate.md).

### Writing targets

Warnings fail the build unless a target turns that off. Other attributes pass
through to `rules_scala`.

## Quality

| Check | Default tools |
| --- | --- |
| Format | `scalafmt` |
| Lint | `typos` |
| Typecheck | `scalac` |

`scalafmt` needs a `.scalafmt.conf` bound with `scalafmt_config`. See the
[quality config table](https://github.com/devhusdk/rules_dx/blob/main/docs/cli/commands/quality.md).

### Tiers

| Tier | `scalac` | `scalafix` | `wartremover` |
| --- | --- | --- | --- |
| `standard` | Compiler warnings, fatal | `RemoveUnused`, `LeakingImplicitClassVal`, `NoValInForComprehension`, `NoAutoTupling`, `DisableSyntax` with `noFinalize`, `noReturns` and `noValInAbstract` | `ArrayEquals`, `ArrayToString`, `EitherProjectionPartial`, `IterableOps`, `Null`, `OptionPartial`, `Return` and `TryPartial` |
| `strict` | Scala 2: `-Wdead-code`, `-Wextra-implicit`, `-Wnumeric-widen`, `-Woctal-literal`, `-Wperformance`, `-Wunnamed-boolean-literal-strict`, `-Wtostring-interpolated`, `-Wmultiarg-infix` and `-Xlint:_`. Scala 3: `-Ysafe-init` and `-Wall`. Warnings are fatal | Standard rules plus `ProcedureSyntax`, `RedundantSyntax`, `ExplicitResultTypes`, `OrganizeImports` and every `DisableSyntax` option | Every wart of the pinned plugin for your Scala version except `Unsafe` (its members are listed one by one), `Equals` (bans every `==`) and `Recursion` (bans every non-tail recursion) |

## Bench and fuzz

### Fuzzing

`scala_fuzz_test` builds a Jazzer fuzz target for `dx fuzz`, like
`java_fuzz_test`:

```python
load("@rules_dx//scala:defs.bzl", "scala_fuzz_test")

scala_fuzz_test(
    name = "parse_fuzz",
    srcs = ["ParseFuzz.scala"],
    target_class = "pkg.ParseFuzz",
)
```

The target class needs a static `fuzzerTestOneInput(data: Array[Byte])`. A
method on a top-level `object` is static.

### Benchmarks

`scala_bench` runs JMH benchmarks and writes `dx-bench.json` for `dx bench`,
like `java_bench`:

```python
load("@rules_dx//scala:defs.bzl", "scala_bench")

scala_bench(
    name = "sum_bench",
    srcs = ["Sum.scala"],
)
```

Write each benchmark as a non-final `class` with a public no-argument
constructor, not as an `object`. scalac runs no Java annotation processors,
so the rule runs the JMH bytecode generator over the compiled classes and
compiles the Java it writes.

## API docs

`dx docs` documents Scala 2.13 libraries only. On any other Scala version,
`dx docs` skips your Scala libraries, and `scala_doc_shard` fails with
`only Scala 2.13 is supported`.

## Toolchain

### Scala versions

rules_dx builds with Scala 2.13.18 by default, and with 3.3.9 for targets that
ask for it. To choose your own versions, add this to your `MODULE.bazel`:

```starlark
scala_config = use_extension("@rules_dx//scala:extensions.bzl", "scala_config")
scala_config.settings(
    scala_version = "2.13.18",
    scala_versions = ["3.3.9", "2.12.21"],
)
```

`scala_version` is the default. `scala_versions` lists the others. rules_dx
sets up a compiler and a test toolchain for each one. A target picks a version
with the `@rules_scala_config//:scala_version` build setting, for example
`--@rules_scala_config//:scala_version=2.12.21`. Only your root module's
`settings` count, and it may appear once.

## Platforms

See the [support matrix](https://github.com/devhusdk/rules_dx/blob/main/docs/support-matrix.md).
