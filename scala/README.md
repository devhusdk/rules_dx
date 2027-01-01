# Scala

Build, run and test Scala code with rules_dx.
The [Scala page](https://devhusdk.github.io/rules_dx/docs/languages/scala.html) shows setup, every rule and the tools dx runs.

## Checks

`dx lint //app:server` checks one target. Tag it `no-format`, `no-lint` or
`no-typecheck` to turn a check off. The target names `<name>.format`,
`<name>.lint` and `<name>.typecheck` are reserved (`<name>_bin.*` for
`scala_fuzz_test` and `scala_bench`).

## Dependencies

List Maven artifacts in `gradle/libs.versions.toml`:

```toml
[libraries]
guava = "com.google.guava:guava:33.4.0-jre"
```

Run `dx generate --apply`. It writes `maven_install.json`, adds the `@maven` hub
(a Bazel repository with a target per locked artifact) and fills in `deps`. If you
already pin a `maven_install.json` with rules_jvm_external, dx reads it.

```sh
dx add --apply maven:com.google.code.gson:gson 2.13.1
```

The label of an artifact is `@maven//:<group>_<artifact>` with dots and dashes as
underscores, such as `@maven//:com_google_guava_guava`.

### Writing targets

Warnings fail the build. In Scala 2 that includes using a class from a dependency
you didn't list in `deps`. Turn off one kind on a target with `scalacopts`, such as
`scalacopts = ["-Wconf:cat=deprecation:s"]`. Add `-Wconf:any:wv` to see the
category of each Scala 2 warning. To let all warnings of a target
pass, set `scalacopts = ["-Werror:false"]`. Java sources get the same lint as
`java_library`; let their warnings pass with `javacopts = ["-Werror:none"]`.
Other attributes pass to `rules_scala`.

### Programs from an sbt project

`dx generate` writes a `scala_binary` for an object with `main`, one that extends
`App` or a `@main` method. If `main` comes from a library, such as cats-effect's
`IOApp`, write it yourself:

```starlark
load("@rules_dx//scala:defs.bzl", "scala_binary")

scala_binary(
    name = "Main",
    main_class = "com.example.quickstart.Main",
    runtime_deps = [
        ":quickstart",
        "@maven//:ch_qos_logback_logback_classic",
    ],
)
```

`runtime_deps` is for libraries no source imports (`Runtime` in `build.sbt`).
Compiler plugins (`addCompilerPlugin`) go in `plugins`:

```starlark
scala_library(
    name = "greeter",
    srcs = ["Greeter.scala"],
    plugins = ["@maven//:org_typelevel_kind_projector_2_13_18"],
)
```

`dx generate` keeps both.

## Twirl templates

`twirl_library` compiles [Twirl](https://www.playframework.com/documentation/latest/ScalaTemplates)
templates (`.scala.html`, `.txt`, `.xml`, `.js`) into a Scala library, with the
same names as in sbt:

```starlark
load("@rules_dx//scala:defs.bzl", "scala_library", "twirl_library")

twirl_library(
    name = "views",
    srcs = glob(["**/*.scala.html"]),
    template_package = "views",
    deps = ["@maven//:org_playframework_twirl_twirl_api_2_13"],
)

scala_library(
    name = "pages",
    srcs = ["Pages.scala"],
    deps = [":views"],
)
```

Set `template_package` to the package of this folder (omit at the template root),
and `imports` to your sbt `TwirlKeys.templateImports`. `deps` needs `twirl-api`
and what the templates use (`scala-xml` on Scala 3). `dx generate` writes this
for `views` and `src/main/twirl` folders. Warnings in your template code fail the
build, as in `scala_library`, except those that the code Twirl generates causes:
unused imports, `$name` in template text, and a type inferred as `Any`.

## Source layout

Put sources under `src/main/scala`, or the Scala folder of another source
set, such as `src/main/scala-2.13`. `dx generate` fails on a file elsewhere, and
prints the `mkdir` and `git mv` that move it. Targets you write yourself are
exempt. In a Play app (`app/` beside `conf/`), sources go in `app/` and tests in
`test/`.

## Tests

Put test files under `src/test/scala`. `dx generate` fails on a file that holds
tests anywhere else, and prints the `git mv` that moves it.

`scala_test` runs ScalaTest. For others, set `runner`:

| Framework                                   | `runner`         | `runtime_deps`                            |
| ------------------------------------------- | ---------------- | ----------------------------------------- |
| MUnit, uTest                                | `sbt`            | none                                      |
| ZIO Test, specs2 and others that run in sbt | `sbt`            | the sbt connector, such as `zio-test-sbt` |
| JUnit Jupiter                               | `junit_platform` | the Jupiter engine and the JUnit launcher |

```starlark
load("@rules_dx//scala:defs.bzl", "scala_test")

scala_test(
    name = "greet_suite",
    srcs = ["GreetSuite.scala"],
    runner = "sbt",
    deps = ["@maven//:org_scalameta_munit_2_13"],
)
```

`dx generate` writes this for you. A test with no tests, or one that exits the JVM
early, fails.

## Quality

| Check     | Default tools                   |
| --------- | ------------------------------- |
| Format    | `scalafmt`                      |
| Lint      | `ast_grep`, `scalafix`, `typos` |
| Typecheck | `scalac`                        |

`scalac` runs with strict warnings, and the typecheck includes
[WartRemover](https://www.wartremover.org), with most warts on.

For your own formatting:

1. Copy [our config](https://github.com/devhusdk/rules_dx/blob/main/core/quality/configs/scalafmt/config.conf) to
   `.scalafmt.conf` at the root and change it. Keep the `version` line as it is;
   another version fails.
2. Remove the `runner.dialect` line. dx then uses the Scala version of each target.
3. Run `dx sync` and commit `.dx/bazelrc`.

For your own rules, run `dx config override scalafix`. It writes `.scalafix.conf`
at the root. See
[configs you copy](../docs/cli/commands/config.md#configs-you-copy) and the
[quality config table](https://devhusdk.github.io/rules_dx/docs/quality-configs.html#native-files).

Java files in a Scala target are not checked with Error Prone; move them to a
`java_library` for that.

## Bench and fuzz

`scala_fuzz_test` is a Jazzer target for [`dx fuzz`](https://github.com/devhusdk/rules_dx/blob/main/docs/cli/commands/fuzz.md).
The class needs a static `fuzzerTestOneInput(data: Array[Byte])`, such as a method
on a top-level `object`:

```python
load("@rules_dx//scala:defs.bzl", "scala_fuzz_test")

scala_fuzz_test(
    name = "parse_fuzz",
    srcs = ["ParseFuzz.scala"],
    target_class = "pkg.ParseFuzz",
)
```

`scala_bench` runs JMH benchmarks for [`dx bench`](https://github.com/devhusdk/rules_dx/blob/main/docs/cli/commands/bench.md),
like `java_bench`. Write each benchmark as a non-final `class` with a no-argument
constructor, not an `object`:

```python
load("@rules_dx//scala:defs.bzl", "scala_bench")

scala_bench(
    name = "sum_bench",
    srcs = ["Sum.scala"],
)
```

## API docs

`dx docs` documents Scala 2.13 libraries only and skips others.

## Toolchain

### Scala versions

The default is Scala 2.13.18, with 3.3.9 for targets that ask. To change that in
your root `MODULE.bazel` (once):

```starlark
scala = use_extension("@rules_dx//scala:extensions.bzl", "scala")
scala.toolchain(
    scala_version = "2.13.18",
    scala_versions = ["3.3.9", "2.12.21"],
)
```

You can write a release line such as `3.3`. Other versions fail and list what's
accepted (3.1 and 3.2 can't read the JDK rules_dx uses). `dx init` adds the tag
for sbt or Maven projects on another line.

Set `scala_version` on one target, or for a whole build:

```sh
bazel build --@rules_dx//scala:scala_version=2.12.21 //...
```

## Platforms

See the [support matrix](https://devhusdk.github.io/rules_dx/docs/support-matrix.html).
