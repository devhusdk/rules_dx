# Kotlin

Build, run and test Kotlin code with rules_dx.
The [Kotlin page](https://devhusdk.github.io/rules_dx/docs/languages/kotlin.html) shows setup, every rule and the tools dx runs.

## Checks

`dx lint //app:server` checks one target. Tag it `no-format`, `no-lint` or
`no-typecheck` to turn a check off. The target names `<name>.format`,
`<name>.lint` and `<name>.typecheck` are reserved (`<name>_bin.*` for
`kotlin_fuzz_test` and `kotlin_bench`).

## Opt-in markers

List the markers of `@RequiresOptIn` APIs that a target may use in `opt_in`:

```python
kotlin_library(
    name = "server",
    srcs = ["Server.kt"],
    opt_in = ["kotlin.contracts.ExperimentalContracts"],
)
```

`dx generate` writes it from `optIn(...)` and `-opt-in=` in the module's `build.gradle.kts`.
It adds markers and keeps the ones you wrote.

## Dependencies

### Internal members

List a `kotlin_library` in `associates` to use its `internal` members, and not in
`deps` too. `dx generate` does this for targets under `src/test`.

```python
kotlin_library(
    name = "greet_testing",
    srcs = ["GreetTesting.kt"],
    associates = [":greet"],
)
```

### Multiplatform code

Compile common and JVM code in one `kotlin_library`, with the common files also in
`common_srcs`:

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

`dx generate` writes this for `commonMain` and `jvmMain`. It also adds a source set
between them, such as `src/zlibMain`, when `jvmMain` has the `actual` declarations
for its `expect` declarations, or when it has `actual` declarations for `commonMain`
that `jvmMain` lacks.

With both `src/commonTest` and `src/jvmTest`, `dx generate` writes one `kotlin_test`
in `src/`. It holds them and the other JVM `*Test` source sets, as Gradle's
`jvmTest` task does.

A module whose `kotlin { }` block lists only targets such as `js` or `linuxX64` gets no
Bazel target, because dx builds Kotlin for the JVM. `dx generate` names each module it
skips. If a helper function or a plugin adds targets, dx builds the module.

### Third-party dependencies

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
underscores, such as `@maven//:com_google_guava_guava`. For a multiplatform
library, dx also locks the JVM artifact, such as `@maven//:io_mockk_mockk_jvm`.

### Protobuf

`dx generate` writes a `kotlin_proto_library` next to each `java_proto_library`
once your project has Kotlin sources and depends on `rules_kotlin`. It adds the
Kotlin builders for your messages:

```python
load("@rules_dx//java:proto.bzl", "java_proto_library")
load("@rules_dx//kotlin:proto.bzl", "kotlin_proto_library")
load("@rules_dx//protobuf:defs.bzl", "protobuf_library")

protobuf_library(
    name = "person_proto",
    srcs = ["person.proto"],
)

java_proto_library(
    name = "person_java_proto",
    proto = ":person_proto",
)

kotlin_proto_library(
    name = "person_kt_proto",
    java_proto = ":person_java_proto",
    proto = ":person_proto",
)
```

```kotlin
val grace = person { name = "Grace" }
```

A target that depends on it also gets the Java classes. The builders cover your
own `.proto` files, not well-known types such as `google.protobuf.Timestamp`.
For gRPC, use the `java_grpc_library` stubs.

### Writing targets

Warnings fail the build. Turn off one by its Kotlin name:

```python
load("@rules_dx//kotlin:defs.bzl", "kotlin_library", "kotlinc_options")

kotlinc_options(
    name = "legacy_opts",
    base = "@rules_dx//kotlin:kotlinc_opts",
    x_warning_level = {"DEPRECATION": "disabled"},
)

kotlin_library(
    name = "legacy",
    srcs = ["Legacy.kt"],
    kotlinc_opts = ":legacy_opts",
)
```

To let all warnings of a target pass, set `warn = "report"` instead of
`x_warning_level`.

`kotlin_test` without `test_class` runs every top-level test class in `srcs`.
Java sources get the same lint as `java_library`; change it with a
`kt_javac_options` target in `javac_opts`. To compile one target for another Java
version, set `jvm_target`, such as `"11"`, in its
[compiler options](#compiler-options). With `"1.8"` and Java sources, add
`-options` and `-classfile` to `x_lint`. Other attributes pass to the
`kt_jvm_*` rules.

### Compiler options

To set options for every Kotlin target, as `compilerOptions` does in Gradle,
declare a `kotlinc_options` target:

```python
load("@rules_dx//kotlin:defs.bzl", "kotlinc_options")

kotlinc_options(
    name = "kotlinc_opts",
    visibility = ["//visibility:public"],
    x_jsr_305 = "strict",
    x_optin = ["kotlin.ExperimentalStdlibApi"],
)
```

It takes the attributes of `kt_kotlinc_options` from `rules_kotlin`.

Point the flag at it in `.bazelrc`:

```text
common --@rules_dx//kotlin:kotlinc_opts=//:kotlinc_opts
```

Your target replaces the rules_dx defaults, which include `-Xjsr305=strict`.
Warnings still fail the build, unless you set `warn`.

For one target, set `kotlinc_opts` to a `kotlinc_options` target. It applies
instead of the project options. Add `base = "@rules_dx//kotlin:kotlinc_opts"` to
it to keep them. `dx generate` keeps `kotlinc_opts`.

`dx init` copies the standard library opt-ins (`kotlin.`) of a Gradle build's JVM
compilations to `gradle/kotlinc/BUILD.bazel` and adds the flag to `.bazelrc`.
They then apply to every Kotlin target. It lists the other opt-ins, which a
target without the library on its classpath can't name. It doesn't copy other
compiler options.

### Compiler plugins

`dx generate` adds `@rules_dx//kotlin:compose` to the `plugins` of every
Kotlin target whose sources import `androidx.compose` or
`androidx.activity.compose`, unless you list your own plugins there;
then it names the target so you can add it.

Other Gradle compiler plugins aren't carried over; `dx init` lists them. For
`kotlinx.serialization`:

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

kotlin_library(
    name = "user",
    srcs = ["User.kt"],
    plugins = ["//tools/kotlin:serialization"],
    deps = ["@maven//:org_jetbrains_kotlinx_kotlinx_serialization_core_jvm"],
)
```

`dx generate` keeps `plugins`.

### Symbol processors in your repository

`dx generate` doesn't run a KSP processor that you build yourself, so wire it
by hand. Declare it next to the processor's library. The library needs a
`META-INF/services/com.google.devtools.ksp.processing.SymbolProcessorProvider`
resource that names the provider class. KSP finds processors through that file,
not through `processor_class`. Without it the build runs KSP, generates nothing,
and fails only where your code uses a generated class.

```python
load("@rules_kotlin//kotlin:core.bzl", "kt_ksp_plugin")

kt_ksp_plugin(
    name = "ksp",
    processor_class = "com.example.codegen.ExampleProcessorProvider",
    visibility = ["//visibility:public"],
    deps = [":kotlin"],
)
```

Then add it to `plugins` of each target that needs the generated code:

```python
kotlin_library(
    name = "user",
    srcs = ["User.kt"],
    plugins = ["//codegen/src/main/kotlin/com/example/codegen:ksp"],
)
```

For an annotation processor, use
[`java_plugin`](https://bazel.build/reference/be/java#java_plugin) the same
way.

## Source layout

Put sources under `src/main/kotlin`, or the Kotlin folder of another source
set, such as `src/commonMain/kotlin` (Kotlin also goes in `src/main/java`). `dx generate` fails on a file elsewhere, and
prints the `mkdir` and `git mv` that move it. Targets you write yourself are
exempt. In a Play app (`app/` beside `conf/`), sources go in `app/` and tests in
`test/`.

## Tests

Put test files under `src/test/kotlin`, or in a multiplatform test source set such
as `src/commonTest/kotlin` or `src/jvmTest/kotlin`. `dx generate` fails on a file
that holds tests anywhere else, and prints the `git mv` that moves it.

JUnit 4 tests run as they are. For JUnit 5 and later, set `runner`:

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

`dx generate` writes this for you. A JUnit Platform test with no tests fails.
Android instrumented tests get no target.

`kotlin.test.Test` works with `org.jetbrains.kotlin:kotlin-test` in your catalog.
[Kotest](https://kotest.io) specs work with `io.kotest:kotest-runner-junit5-jvm`:
`dx generate` writes a test for each spec in a `*Spec.kt` or `*Test.kt` file.

## Quality

| Check     | Default tools                 |
| --------- | ----------------------------- |
| Format    | `ktfmt`                       |
| Lint      | `ast_grep`, `detekt`, `typos` |
| Typecheck | `kotlinc`                     |

`detekt` runs every rule except `AbsentOrWrongFileLicense`. It gets the classpath
of a Kotlin target, so rules that need types run. Files outside a JVM target are
checked without them. `kotlinc` uses `-Wextra` and `-Werror`, plus
`-Xjsr305=strict` unless you set your own compiler options. For your own `detekt.yml` or
baseline, see [detekt config](../docs/cli/commands/config.md#detekt-config).
Java files in a Kotlin target are not typechecked with Error Prone; move them to a
`java_library` for that.

## Bench and fuzz

`kotlin_bench` runs JMH benchmarks like `java_bench`. `kotlin_fuzz_test` is a
Jazzer target for [`dx fuzz`](https://github.com/devhusdk/rules_dx/blob/main/docs/cli/commands/fuzz.md). The class has
`fuzzerTestOneInput(data: ByteArray)` in an `object`, marked `@JvmStatic`:

```python
load("@rules_dx//kotlin:defs.bzl", "kotlin_fuzz_test")

kotlin_fuzz_test(
    name = "parse_fuzz",
    srcs = ["ParseFuzz.kt"],
    target_class = "pkg.ParseFuzz",
)
```

## Platforms

See the [support matrix](https://devhusdk.github.io/rules_dx/docs/support-matrix.html).
