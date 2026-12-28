# Scala

This directory helps you build, run and test Scala code with rules_dx.
The [Scala page](https://devhusdk.github.io/rules_dx/docs/languages/scala.html) shows setup, every rule and the tools dx runs.

## Checks

To run one check of one target, name both:

```sh
dx lint //app:server
```

Use `dx format` or `dx typecheck` for the other checks.

To turn one check off for a target, add the tag `no-format`, `no-lint` or `no-typecheck`.

Each `scala_library`, `scala_binary` and `scala_test` also declares its checks as targets: `<name>.format`, `<name>.lint` and
`<name>.typecheck`. For `scala_fuzz_test` and `scala_bench`, they start with `<name>_bin`
instead of `<name>`. These names are reserved. If your `BUILD` file already has a
target with one of them, Bazel stops with an error that the name is already used.
Rename your target, or turn that check off with its tag.

## Dependencies

List your Maven artifacts in `gradle/libs.versions.toml`:

```toml
[libraries]
guava = "com.google.guava:guava:33.4.0-jre"
```

Then run `dx generate --apply`. It writes `maven_install.json`, adds the
`@maven` hub to `MODULE.bazel` and fills in the `deps` of your targets. A hub
is one Bazel repository that holds a target for every locked artifact.

To add another package and refresh the lock:

```sh
dx add --apply maven:com.google.code.gson:gson 2.13.1
```

Each artifact is the label `@maven//:<group>_<artifact>`, with dots and dashes
turned into underscores, for example `@maven//:com_google_guava_guava`. If you
already pin a `maven_install.json` with rules_jvm_external, `dx generate`
reads that one.

### Writing targets

Targets compile with `-deprecation` and `-feature`, and Scala 2.13 also with
`-Xlint:_`. Warnings fail the build. In Scala 2, naming a class or object from
a dependency that is not in the target's own `deps` is such a warning. A
library that only the compiler uses, through a macro, an implicit or an
inferred type, does not need to be in `deps`. Set `warnings_as_errors = False`
on a target to allow warnings.

The Java sources of a target get the same lint as `java_library`. Other
attributes pass through to `rules_scala`.

### Programs from an sbt project

`dx generate` writes a `scala_binary` for an object with a `main` method, an
object that extends `App`, and a `@main` method. For an object that gets its
`main` from a library, such as `IOApp` of cats-effect, write the binary
yourself, in the `BUILD.bazel` next to the source:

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

Then start it with `dx run //src/main/scala/com/example/quickstart:Main`.

List libraries that no source imports in `runtime_deps`, such as the ones
marked `Runtime` in `build.sbt`. Without `logback-classic` here, the program
runs but logs nothing.

List a compiler plugin, `addCompilerPlugin` in `build.sbt`, in `plugins` of
each target that needs it:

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
templates (`.scala.html`, `.scala.txt`, `.scala.xml` and `.scala.js`) to a Scala library:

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

The names are the same as in sbt: `views/users/list.scala.html` is `views.html.users.list`.

- `template_package` is the package of the folder that holds the `BUILD` file. Leave it out when that folder is the root of your templates.
- `imports` lists what every template imports, such as `["models._"]`. Copy it from `TwirlKeys.templateImports` in your sbt build.
- `deps` needs the `twirl-api` artifact and the libraries that your templates use. Scala 3 also needs `scala-xml`.

`dx generate` writes this target for each `views` folder and each `src/main/twirl` folder. It sets
`template_package`, and `imports` for a Play project. It keeps the `imports` you change.

Warnings in the compiled templates are off. Set `warnings_as_errors = True` to make them fail the build.

## Tests

A `scala_test` runs ScalaTest suites. For another test framework, set `runner`:

| Framework                                   | `runner`         | `runtime_deps`                                              |
| ------------------------------------------- | ---------------- | ----------------------------------------------------------- |
| MUnit, uTest                                | `sbt`            | none                                                        |
| ZIO Test, specs2 and others that run in sbt | `sbt`            | the library that connects it to sbt, such as `zio-test-sbt` |
| JUnit Jupiter                               | `junit_platform` | the Jupiter engine and the JUnit launcher                   |

```starlark
load("@rules_dx//scala:defs.bzl", "scala_test")

scala_test(
    name = "greet_suite",
    srcs = ["GreetSuite.scala"],
    runner = "sbt",
    deps = ["@maven//:org_scalameta_munit_2_13"],
)
```

`dx generate` writes all of this for you.

A `scala_test` whose suites have no test fails. A filter that matches nothing,
or an ignored test, does not. The same holds for a `main_class` of
`org.junit.platform.console.ConsoleLauncher`, the JUnit console launcher.

A `scala_test` that ends the JVM before its suites have ended fails, also with
`System.exit(0)`. A test with its own `main_class` keeps its exit code.

## Quality

| Check     | Default tools                   |
| --------- | ------------------------------- |
| Format    | `scalafmt`                      |
| Lint      | `ast_grep`, `scalafix`, `typos` |
| Typecheck | `scalac`                        |

`dx typecheck` runs no `javac` check with Error Prone on the Java files of a
Scala target, and prints a note that names them. To check them, move them to a
`java_library`.

`scalafmt` runs the shipped config. To change it, put your own `.scalafmt.conf`
at the workspace root. The dialect is your `runner.dialect`; if you set none, it
follows the Scala version and the option `-Xsource:3` of the target. The copy
that `dx config override scalafmt` makes sets `scala213`, so for Scala 3 change it
there to `scala3`. See the
[quality config table](https://devhusdk.github.io/rules_dx/docs/quality-configs.html#native-files).

`scalafix` gets the Scala version and the `-Xsource:3` option of the target too.
It uses the `.scalafix.conf` at the workspace root instead of the config rules_dx
ships. To start from a copy of the shipped rules, run `dx config override scalafix`.
See [configs you copy](../docs/cli/commands/config.md#configs-you-copy).
In a file that `dx lint --apply` changed, only its syntactic rules run again,
because the semantic rules need a new build. The next `dx lint` runs them all.

### Shipped config

| `scalac`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       | `scalafix`                                                                                                                                                                                             | `wartremover`                                                                                                                                                                                                                                                                                                                     |
| -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Scala 2: `-deprecation`, `-feature`, `-Wdead-code`, `-Wextra-implicit`, `-Wnumeric-widen`, `-Woctal-literal`, `-Wperformance`, `-Wunnamed-boolean-literal-strict`, `-Wtostring-interpolated`, `-Wmultiarg-infix` and `-Xlint:_`. Scala 2.12 has its own names for these and lacks some. Scala 3: `-deprecation`, `-feature`, `-explain`, `-Wsafe-init` (`-Ysafe-init` before 3.5) and `-Wall` (3.4: `-Wenum-comment-discard`, `-Wimplausible-patterns`, `-Wshadow:all` and `-Wunused:all`). Warnings are fatal | `RemoveUnused`, `LeakingImplicitClassVal`, `NoValInForComprehension`, `NoAutoTupling`, `ProcedureSyntax`, `RedundantSyntax`, `ExplicitResultTypes`, `OrganizeImports` and every `DisableSyntax` option | Every wart of the pinned plugin for your Scala version except `Unsafe` (its members are listed one by one), `Equals` (bans every `==`), `Recursion` (bans every non-tail recursion) and, on Scala 2, `Any` (fires on a call that passes a type such as `F[_]`) and `Nothing` (fires on a call that leaves a default argument out). Test rules skip `NonUnitStatements`, because test assertions such as ScalaTest matchers return a value |

The wartremover plugin for Scala 3.4.3, 3.5.2 and 3.6.4 has no
`SynchronizedValueBasedClasses` wart, so it is not checked there.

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
constructor, not as an `object`.

## API docs

`dx docs` documents Scala 2.13 libraries only. On any other Scala version,
`dx docs` skips your Scala libraries, and `bazel build //path:name.docs` builds
nothing.

## Toolchain

### Scala versions

rules_dx builds with Scala 2.13.18 by default, and with 3.3.9 for targets that
ask for it. To choose your own versions, add this to your `MODULE.bazel`:

```starlark
scala = use_extension("@rules_dx//scala:extensions.bzl", "scala")
scala.toolchain(
    scala_version = "2.13.18",
    scala_versions = ["3.3.9", "2.12.21"],
)
```

`scala_version` is the default. `scala_versions` lists the others. rules_dx
sets up a compiler and a test toolchain for each one. Only your root module's
`toolchain` tag counts, and it may appear once.

rules_dx accepts one exact version of each release line it supports. Write the
line, such as `3.3`, to get that version. With any other version, such as
`2.13.0`, the build stops and the error lists the accepted ones.
`dx init` adds the `toolchain` tag for an sbt or Maven project that uses
another line.
Scala 3.1 and 3.2 cannot read the class files of the JDK rules_dx uses.

To build one target with another version, set its `scala_version`:

```starlark
load("@rules_dx//scala:defs.bzl", "scala_library")

scala_library(
    name = "greeter",
    srcs = ["Greeter.scala"],
    scala_version = "2.12.21",
)
```

Scala 2 targets get `scala-reflect` from the compiler, so `dx generate` does not
add it to their `deps`. It does add the Maven library to Scala 3 targets.

To build everything in one command with another version, pass the flag:

```sh
bazel build --@rules_dx//scala:scala_version=2.12.21 //...
```

## Platforms

See the [support matrix](https://devhusdk.github.io/rules_dx/docs/support-matrix.html).
