# Java

Build, run and test Java code with rules_dx.
The [Java page](https://devhusdk.github.io/rules_dx/docs/languages/java.html) shows setup, every rule and the tools dx runs.

## Checks

`dx lint //app:server` checks one target. Tag it `no-format`, `no-lint` or
`no-typecheck` to turn a check off. The target names `<name>.format`,
`<name>.lint` and `<name>.typecheck` are reserved (`<name>_bin.*` for
`java_fuzz_test` and `java_bench`).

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

### Other Maven repositories

dx locks from Maven Central and
[a few others](https://github.com/devhusdk/rules_dx/blob/main/docs/cli/commands/init.md#maven-gradle-and-sbt-projects)
for Android and Gradle libraries. When your Gradle or Maven build declares other
repositories, `dx generate` writes them to `MODULE.bazel` for you. To add one
later, list every repository you need, Maven Central too:

```starlark
maven = use_extension("@rules_dx//java:extensions.bzl", "maven")
maven.from_toml(
    name = "maven",
    libs_versions_toml = "//:gradle/libs.versions.toml",
)
maven.install(
    name = "maven",
    lock_file = "//:maven_install.json",
    repositories = [
        "https://repo1.maven.org/maven2/",
        "https://packages.confluent.io/maven/",
    ],
)
use_repo(maven, "maven")
```

Then run `dx generate --apply`. The lock reads only the repositories in the
list, so add `https://maven.google.com/` for Android libraries and
`https://plugins.gradle.org/m2/` for Gradle plugins.

### Writing targets

`java_binary` takes `main_class` from the source named like the target
(`Greet.java` for `Greet`), else from the package path and name. Set `main_class`
if there is no Java root such as `src/main/java`.

`java_test` without `test_class` runs every top-level test class in `srcs`
(a class listed by a JUnit 4 suite runs only in the suite).

### Resources

Files in `src/main/resources` and `src/test/resources` go on the class path. Add
other folders with `resources` on your own `java_library`. Resources are inside a
jar, also in tests, so read them with `getResourceAsStream`, not as files.

### Spring Boot

`dx generate` only adds what your code imports. List starters, database drivers
and the folders Spring scans in a library next to the main class:

```starlark
load("@rules_dx//java:defs.bzl", "java_binary", "java_library")

java_library(
    name = "app",
    visibility = ["//visibility:public"],
    runtime_deps = [
        ":shop",
        "//src/main/java/shop/web",
        "@maven//:org_springframework_boot_spring_boot_starter_webmvc",
    ],
)

java_binary(
    name = "ShopApplication",
    main_class = "shop.ShopApplication",
    runtime_deps = [":app"],
)
```

A Spring test needs that library and the test starters. Mark them `# keep` so
`dx generate` leaves them:

```starlark
    runtime_deps = [
        "//src/main/java/shop:app",  # keep
        "@maven//:org_junit_jupiter_junit_jupiter_engine",
        "@maven//:org_junit_platform_junit_platform_launcher",
        "@maven//:org_springframework_boot_spring_boot_starter_webmvc_test",  # keep
    ],
```

If a test fails with `cannot access HttpServletResponse`, add
`@maven//:org_apache_tomcat_embed_tomcat_embed_core` to `deps` with `# keep`.

### Native methods

C or C++ that includes `<jni.h>` needs `deps = ["@rules_dx//java:jni"]`, which
`dx generate` writes. To load it at run time, build a shared library from the
`cc_library` and hand that to your program:

```starlark
load("@rules_dx//cc:defs.bzl", "cc_shared_library")

cc_shared_library(
    name = "add",
    visibility = ["//visibility:public"],
    deps = [":native"],
)
```

```starlark
java_binary(
    name = "Main",
    data = ["//native:add"],
    jvm_flags = [
        "-Djava.library.path=$${JAVA_RUNFILES}/_main/native",
        "--enable-native-access=ALL-UNNAMED",
    ],
    main_class = "app.Main",
    runtime_deps = [":app"],
)
```

`System.loadLibrary("add")` then finds it. Give the library that makes this call
`javacopts = ["-Xlint:-restricted"]`.

### Protobuf and gRPC

`dx generate` writes a `java_proto_library` per `protobuf_library`, plus a
`java_grpc_library` if it has a service. For gRPC, add `io.grpc:grpc-protobuf` and
`io.grpc:grpc-stub` to your Maven dependencies.

```starlark
load("@rules_dx//java:grpc.bzl", "java_grpc_library")
load("@rules_dx//java:proto.bzl", "java_proto_library")
load("@rules_dx//protobuf:defs.bzl", "protobuf_library")

protobuf_library(
    name = "greeter_proto",
    srcs = ["greeter.proto"],
)

java_proto_library(
    name = "greeter_java_proto",
    proto = ":greeter_proto",
)

java_grpc_library(
    name = "greeter_java_grpc",
    java_proto = ":greeter_java_proto",
    proto = ":greeter_proto",
)
```

Set `grpc` if your hub has another name or you use the `grpc-java` module. The
code generator needs glibc 2.34 or newer on Linux. If your lock has a different
`protobuf-java` version from the compiler, `dx generate --apply` adds a
`maven.override`.

## Source layout

Put sources under `src/main/java`, or the Java folder of another source
set, such as `src/testFixtures/java`. `dx generate` fails on a file elsewhere, and
prints the `mkdir` and `git mv` that move it. Targets you write yourself are
exempt. In a Play app (`app/` beside `conf/`), sources go in `app/` and tests in
`test/`.

## Tests

Put test files under `src/test/java`. `dx generate` fails on a file that holds
tests anywhere else, and prints the `git mv` that moves it.

JUnit 4 tests run as they are. For JUnit 5 and later, set `runner`:

```starlark
load("@rules_dx//java:defs.bzl", "java_test")

java_test(
    name = "greet_test",
    srcs = ["GreetTest.java"],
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
`src/androidTest` gets no test: those need a device.

## Quality

| Check     | Default tools                          |
| --------- | -------------------------------------- |
| Format    | `google_java_format`                   |
| Lint      | `ast_grep`, `pmd`, `spotbugs`, `typos` |
| Typecheck | `javac`                                |

`javac` runs with `-Xlint:all,-processing,-serial -parameters -Werror` plus Error
Prone, so warnings fail the build. `pmd` uses the shipped
[`config.xml`](https://github.com/devhusdk/rules_dx/blob/main/core/quality/configs/pmd/config.xml),
and `spotbugs` reports everything. To use your own PMD ruleset (Java rules only),
bind it with `dx_tool_config(tool = "pmd")`. See the
[quality config table](https://devhusdk.github.io/rules_dx/docs/quality-configs.html#native-files).

Turn off a check on one target with `javacopts`:

```python
java_library(
    name = "legacy",
    srcs = ["Legacy.java"],
    javacopts = ["-Xep:ThrowSpecificExceptions:OFF"],
)
```

`-Xlint:-restricted` allows `System.loadLibrary`. For a per-target PMD ruleset,
copy `config.xml`, add `<exclude name="AvoidUsingNativeCode" />` to the category,
and attach it:

```python
load("@rules_dx//core:defs.bzl", "dx_tool_config")

dx_tool_config(
    name = "pmd_jni",
    src = "pmd_jni.xml",
    tool = "pmd",
)

java_library(
    name = "bridge",
    srcs = ["NativeBridge.java"],
    aspect_hints = [":pmd_jni"],
    javacopts = ["-Xlint:-restricted"],
)
```

Turn off one javac warning with `javacopts = ["-Xlint:-rawtypes"]`, and one Error
Prone check with `javacopts = ["-Xep:StringSplitter:OFF"]`.

`warnings_as_errors = False` lets a target build until you have fixed its warnings.
Checks that are errors in Error Prone itself still fail, such as
`ReturnValueIgnored` for an ignored `toUpperCase()` result.

## JDK

Builds, tests and programs run on Eclipse Temurin 25 (Azul Zulu 25 on Windows
Arm).

### Compile for Java 17

The preset sets `--java_language_version=17`. At that level your `java_*`
targets, and the Java sources of your `kotlin_*` and `scala_*` targets, compile
with `--release 17`, so a newer JDK API is an error. `sun.misc.Unsafe` and
`sun.reflect` still compile.

These compile with `-source 17 -target 17` and can call newer JDK APIs:

- A target whose `javacopts` have `--add-exports`, `--add-reads` or
  `--patch-module`, or whose `javac_opts` set `add_exports`.
- A target built for Android, or one that sets `bootclasspath`.
- Java targets that are not `java_*`, `kotlin_*` or `scala_*`.

### Add a root certificate

Temurin leaves out some old root certificates. If you get `unable to find
valid certification path`, add the root to a copy of a trust store:

```bash
cp "$JAVA_HOME/lib/security/cacerts" truststore.p12
keytool -importcert -alias my-root -file my-root.pem -keystore truststore.p12 -storepass changeit
```

```python
load("@rules_dx//java:defs.bzl", "java_binary")

java_binary(
    name = "app",
    srcs = ["App.java"],
    data = ["truststore.p12"],
    jvm_flags = [
        "-Djavax.net.ssl.trustStore=$(rootpath truststore.p12)",
        "-Djavax.net.ssl.trustStorePassword=changeit",
    ],
)
```

To use another JDK, add one of these to `.bazelrc`:

```text
build --java_runtime_version=remotejdk_21
build --java_runtime_version=local_jdk
```

## Bench and fuzz

`java_bench` runs JMH benchmarks under `dx bench`, with no Maven entries needed:

```python
load("@rules_dx//java:defs.bzl", "java_bench")

java_bench(
    name = "sum_bench",
    srcs = ["Sum.java"],
)
```

It runs once under `dx test`. `kotlin_bench` and `scala_bench` work the same way.
`java_fuzz_test(name, srcs, target_class)` is a Jazzer target for
[`dx fuzz`](https://github.com/devhusdk/rules_dx/blob/main/docs/cli/commands/fuzz.md).

## Platforms

See the [support matrix](https://devhusdk.github.io/rules_dx/docs/support-matrix.html).
