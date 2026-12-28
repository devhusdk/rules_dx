# Kotlin

This directory helps you build, run and test Kotlin code with rules_dx.
The [Kotlin page](https://devhusdk.github.io/rules_dx/docs/languages/kotlin.html) shows setup, every rule and the tools dx runs.

## Checks

To run one check of one target, name both:

```sh
dx lint //app:server
```

Use `dx format` or `dx typecheck` for the other checks.

To turn one check off for a target, add the tag `no-format`, `no-lint` or `no-typecheck`.

Each `kotlin_library`, `kotlin_binary` and `kotlin_test` also declares its checks as targets: `<name>.format`, `<name>.lint` and
`<name>.typecheck`. For `kotlin_fuzz_test` and `kotlin_bench`, they start with `<name>_bin`
instead of `<name>`. These names are reserved. If your `BUILD` file already has a
target with one of them, Bazel stops with an error that the name is already used.
Rename your target, or turn that check off with its tag.

## Dependencies

### Internal members

To use the `internal` members of a `kotlin_library`, list it in `associates`.
The target then joins the Kotlin module of that library:

```python
kotlin_library(
    name = "greet_testing",
    srcs = ["GreetTesting.kt"],
    associates = [":greet"],
)
```

Don't list it in `deps` too. You can list several libraries: the target joins the
module of the first one and uses the `internal` members of all of them.

For a target under `src/test`, `dx generate` does this for you: it puts the
Kotlin libraries of the same project folder in `associates`.

### Multiplatform code

A `kotlin_library` compiles the common code of a multiplatform module together
with its JVM code. List the common files in `common_srcs` too, so each `expect`
declaration finds its `actual` one:

```python
kotlin_library(
    name = "platform",
    srcs = [
        "src/commonMain/kotlin/Platform.kt",
        "src/jvmMain/kotlin/Platform.jvm.kt",
    ],
    common_srcs = ["src/commonMain/kotlin/Platform.kt"],
)
```

### Third-party dependencies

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

For a Kotlin multiplatform library, such as `io.mockk:mockk`, dx also locks the
artifact with the classes for the JVM, `@maven//:io_mockk_mockk_jvm`.

### Writing targets

Compiler warnings fail the build. Set `warnings_as_errors = False` on a target
to allow them.

`kotlin_test` without `test_class` runs every top-level test class in `srcs`. Set
`test_class` to run only that class. The Java sources of a target get the same lint as
`java_library`. To change it, point `javac_opts` at a `kt_javac_options` target
with your own `x_lint`. Kotlin and Java sources compile for the Java version in
`--java_language_version`. To change it for one target, set `jvm_target`, such as
`"11"`, in its [compiler options](#compiler-options). With `jvm_target = "1.8"`, a target with Java sources
also needs `-options` and `-classfile` in its `x_lint`, because javac warns about
Java 8. Other attributes pass through to `kt_jvm_library`, `kt_jvm_binary` and
`kt_jvm_test`.

### Compiler options

`kotlinc_opts` takes the label of a `kt_kotlinc_options` target. That rule comes
from rules_kotlin, so add it to your `MODULE.bazel`:

```python
bazel_dep(name = "rules_kotlin")
```

Then write the target, for example in `tools/kotlin/BUILD.bazel`:

```python
load("@rules_kotlin//kotlin:core.bzl", "kt_kotlinc_options")

kt_kotlinc_options(
    name = "java_11",
    jvm_target = "11",
    visibility = ["//visibility:public"],
)
```

Set `kotlinc_opts = "//tools/kotlin:java_11"` on each target that needs it.
`dx init` and `dx generate` do not set the `compilerOptions` of a Gradle build.
`dx init` lists its opt-ins. Set them yourself:

```python
load("@rules_kotlin//kotlin:core.bzl", "kt_kotlinc_options")

kt_kotlinc_options(
    name = "opt_ins",
    visibility = ["//visibility:public"],
    x_optin = ["kotlin.ExperimentalStdlibApi"],
)
```

### Compiler plugins

`dx init` and `dx generate` do not carry over a Kotlin compiler plugin from
Gradle. `dx init` lists the plugins it finds. Declare each one yourself. For `kotlinx.serialization`, add the `bazel_dep` from
[compiler options](#compiler-options), and this target:

```python
load("@rules_kotlin//kotlin:core.bzl", "kt_compiler_plugin")

kt_compiler_plugin(
    name = "serialization",
    compile_phase = True,
    id = "org.jetbrains.kotlin.serialization",
    stubs_phase = True,
    visibility = ["//visibility:public"],
    deps = ["@rules_kotlin//kotlin/compiler:kotlinx-serialization-compiler-plugin"],
)
```

Then list it in `plugins` of each target with a `@Serializable` class:

```python
kotlin_library(
    name = "user",
    srcs = ["User.kt"],
    plugins = ["//tools/kotlin:serialization"],
    deps = ["@maven//:org_jetbrains_kotlinx_kotlinx_serialization_core_jvm"],
)
```

`dx generate` keeps both `plugins` and `kotlinc_opts`.

## Tests

`dx generate` writes no test for `src/androidTest` or `src/androidInstrumentedTest`.
Those tests run on an Android device, and dx does not build them. It names each
file it skips.

Run JUnit 4 tests as they are. For a JUnit Jupiter test (JUnit 5 and later), set `runner`:

```starlark
load("@rules_dx//kotlin:defs.bzl", "kotlin_test")

kotlin_test(
    name = "greet_test",
    srcs = ["GreetTest.kt"],
    runner = "junit_platform",
    test_class = "greet.GreetTest",
    runtime_deps = [
        "@maven//:org_junit_jupiter_junit_jupiter_engine",
        "@maven//:org_junit_platform_junit_platform_launcher",
    ],
    deps = ["@maven//:org_junit_jupiter_junit_jupiter_api"],
)
```

`test_class` is the package and class of the test. Leave it out to run
[every test class in `srcs`](#writing-targets). `dx generate` writes all of
this for you, and adds the engine and the launcher to your lock. It leaves
`test_class` out when the file has another class that can hold tests.

Tests that use `kotlin.test.Test` work too. List `org.jetbrains.kotlin:kotlin-test`
in your version catalog. `dx generate` adds `kotlin-test-junit5` to your lock, or
`kotlin-test-junit` when the lock has JUnit 4 and no Jupiter. If you list one of them
yourself, it uses that one.

[Kotest](https://kotest.io) specs use the same `runner`. List `io.kotest:kotest-runner-junit5-jvm` in your
version catalog. `dx generate` then writes a test for each spec in a file such as `GreetSpec.kt` or `GreetTest.kt`:

```starlark
kotlin_test(
    name = "greet_spec",
    srcs = ["GreetSpec.kt"],
    runner = "junit_platform",
    test_class = "greet.GreetSpec",
    runtime_deps = [
        "@maven//:io_kotest_kotest_runner_junit5_jvm",
        "@maven//:org_junit_platform_junit_platform_launcher",
    ],
    deps = ["@maven//:io_kotest_kotest_framework_api_jvm"],
)
```

A `kotlin_test` with this `runner`, or whose `main_class` is the JUnit console launcher,
`org.junit.platform.console.ConsoleLauncher`, fails when the classes it selects
have no test. A filter that matches nothing, or a disabled test, does not.

## Quality

| Check     | Default tools                 |
| --------- | ----------------------------- |
| Format    | `ktfmt`                       |
| Lint      | `ast_grep`, `detekt`, `typos` |
| Typecheck | `kotlinc`                     |

`dx typecheck` runs no `javac` check with Error Prone on the Java files of a
Kotlin target, and prints a note that names them. To check them, move them to a
`java_library`.

None of them needs a config file. To use your own `detekt.yml` or a baseline, see
[detekt config](../docs/cli/commands/config.md#detekt-config).

### Shipped config

| `detekt`                                                              | `kotlinc`                                                                                                                                  |
| --------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------ |
| Every rule except `AbsentOrWrongFileLicense`; findings fail the check | Compiler warnings plus `-Wextra`, `-Xreport-all-warnings`, `-Werror` and, unless the target sets its own `kotlinc_opts`, `-Xjsr305=strict` |

detekt runs without a classpath, so it skips the rules that need type
information.

## Bench and fuzz

`kotlin_fuzz_test` builds a Jazzer fuzz target for `dx fuzz`, like
`java_fuzz_test`:

```python
load("@rules_dx//kotlin:defs.bzl", "kotlin_fuzz_test")

kotlin_fuzz_test(
    name = "parse_fuzz",
    srcs = ["ParseFuzz.kt"],
    target_class = "pkg.ParseFuzz",
)
```

The target class needs a static `fuzzerTestOneInput(data: ByteArray)`. Put it
in an `object` and mark it `@JvmStatic`.

`kotlin_bench` runs JMH benchmarks for `dx bench`, like `java_bench`.

## Platforms

See the [support matrix](https://devhusdk.github.io/rules_dx/docs/support-matrix.html).
