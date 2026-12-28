# Java

This directory helps you build, run and test Java code with rules_dx.
The [Java page](https://devhusdk.github.io/rules_dx/docs/languages/java.html) shows setup, every rule and the tools dx runs.

## Checks

To run one check of one target, name both:

```sh
dx lint //app:server
```

Use `dx format` or `dx typecheck` for the other checks.

To turn one check off for a target, add the tag `no-format`, `no-lint` or `no-typecheck`.

Each `java_library`, `java_binary` and `java_test` also declares its checks as targets: `<name>.format`, `<name>.lint` and
`<name>.typecheck`. For `java_fuzz_test` and `java_bench`, they start with `<name>_bin`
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

### Other Maven repositories

dx locks from Maven Central, and from
[a few others](https://github.com/devhusdk/rules_dx/blob/main/docs/cli/commands/init.md#maven-gradle-and-sbt-projects)
for Android and Gradle libraries. When a library is in another repository, the
lock stops with `is in none of the repositories that the lock reads`. Let
rules_jvm_external write the lock instead. List every repository you need in
`MODULE.bazel`:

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

Then write the lock, starting from an empty file:

```sh
rm -f maven_install.json
touch maven_install.json
RULES_JVM_EXTERNAL_REPIN=1 bazel run @maven//:pin
dx generate --apply
```

After you change the catalog, run `dx update --apply maven`. dx does not add the
JUnit engine and launcher to this lock. For JUnit 5 tests, list
`org.junit.jupiter:junit-jupiter-engine` and
`org.junit.platform:junit-platform-launcher` in the catalog too.

### Writing targets

Warnings fail the build unless a target turns that off.

`java_binary` works out `main_class` from the source that has the name of the
target, such as `Greet.java` for a target `Greet`. Without such a source, or with
`srcs` in a `select()`, the class comes from the package path and the target name.
When that path has no Java root, such as `src/main/java`, the build fails and asks
you to set `main_class`.

`java_test` without `test_class` runs every top-level test class in `srcs`. Helper
classes without tests do no harm. A class that a JUnit 4 suite in `srcs` lists runs
only as part of the suite. Set `test_class` to run only that class.

### Resources

`dx generate` puts the files of `src/main/resources` and `src/test/resources`
on the class path. Code in `src/main/java` then reads
`src/main/resources/shop/prices.json` with
`getResourceAsStream("/shop/prices.json")`. For files in another folder, list
them in `resources` of your own `java_library`.

Resources are in a jar, also in tests. `Paths.get(url.toURI())` and
`new File(url.getFile())` on a URL from `getResource` then fail, although they
work with Maven. Read the resource with `getResourceAsStream`.

### Spring Boot

`dx generate` gives a target the libraries and folders that its code imports.
A Spring Boot app also needs what no file imports: the starters, a database
driver, and the folders where Spring looks for your classes. List them once,
in a library next to the main class, such as `src/main/java/shop/BUILD.bazel`:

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

Without the starter, the app prints the Spring banner and stops. Take the
libraries from the `runtimeOnly` and starter lines of your old build.

A test that starts Spring needs the library and the test starters too. Add them
with `# keep`, so that `dx generate` leaves them there:

```starlark
    runtime_deps = [
        "//src/main/java/shop:app",  # keep
        "@maven//:org_junit_jupiter_junit_jupiter_engine",
        "@maven//:org_junit_platform_junit_platform_launcher",
        "@maven//:org_springframework_boot_spring_boot_starter_webmvc_test",  # keep
    ],
```

If a test stops at `cannot access HttpServletResponse`, add
`@maven//:org_apache_tomcat_embed_tomcat_embed_core` to its `deps`, also with
`# keep`.

### Native methods

A C or C++ library that includes `<jni.h>` needs
`deps = ["@rules_dx//java:jni"]`. `dx generate` writes that too. The target
uses the headers of your JDK, and those of the NDK on Android.

### Protobuf and gRPC

`dx generate` writes a `java_proto_library` for each `protobuf_library`, and a
`java_grpc_library` when it has a service. For gRPC, add
`io.grpc:grpc-protobuf` and `io.grpc:grpc-stub` to your Maven dependencies.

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

- `grpc` lists the gRPC libraries that the stubs need. The default is
  `grpc-protobuf` and `grpc-stub` from `@maven`. Set it when your hub has
  another name, or when you use the `grpc-java` module.
- The code generator is downloaded, not compiled. On Linux it needs glibc 2.34
  or newer. Windows on Arm runs the x86_64 one.
- Generated classes only run with the `protobuf-java` of their compiler. When
  your Maven lock has another version, `dx generate --apply` adds a
  `maven.override` to `MODULE.bazel`, so your program gets one copy.

## Tests

`dx generate` writes no test for `src/androidTest`. Those tests run on an Android
device, and dx does not build them. It names each file it skips.

Run JUnit 4 tests as they are. For a JUnit Jupiter test (JUnit 5 and later), set `runner`:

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

`test_class` is the package and class of the test. Leave it out to run
[every test class in `srcs`](#writing-targets). `dx generate` writes all of
this for you, and adds the engine and the launcher to your lock. It leaves
`test_class` out when the file has another class that can hold tests.

A `java_test` with this `runner`, or whose `main_class` is the JUnit console launcher,
`org.junit.platform.console.ConsoleLauncher`, fails when the classes it selects
have no test. A filter that matches nothing, or a disabled test, does not.

## Quality

| Check     | Default tools                          |
| --------- | -------------------------------------- |
| Format    | `google_java_format`                   |
| Lint      | `ast_grep`, `pmd`, `spotbugs`, `typos` |
| Typecheck | `javac`                                |

`pmd` uses the shipped ruleset below. To use your own, bind it with `dx_tool_config(tool = "pmd")`. `pmd`
carries only the Java rules, so the ruleset can name only those. See the
[quality config table](https://devhusdk.github.io/rules_dx/docs/quality-configs.html#native-files).

### Shipped config

| `javac`                                                                                                                                                                                                   | `pmd`                                                                                                                                                  | `spotbugs`                                              |
| --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------- |
| Compile flags above plus `-Xlint:all,-processing,-serial` and `-Werror`. Error Prone reports its warnings and a chosen list of off-by-default checks as warnings, and `-Werror` makes them fail the build | Every PMD category, without the rules that [`config.xml`](https://github.com/devhusdk/rules_dx/blob/main/core/quality/configs/pmd/config.xml) excludes | Every rank and confidence, with maximum analysis effort |

Error Prone leaves out the nullness annotation checks, checks that need an
Android API level or the errorprone annotations library, `CannotMockFinalClass`
and `CannotMockMethod` (Mockito 5 mocks final classes and methods), and `Var`,
`Varifier`, `UnnecessaryFinal` and `MissingDefault`, which contradict other
enabled rules. Checks for Android, Dagger, Guice, Flogger, Mockito, Truth and
AutoValue code are on and report only when your code uses that library. A `-Xep:Check:OFF` or `-Xep:Check:ERROR` in your `javacopts`
overrides the shipped setting for that check.

### Warnings

`java_library`, `java_binary` and `java_test` compile with
`-Xlint:all,-processing,-serial -parameters -Werror`. Error Prone runs with
these checks as errors: `EmptyCatch`, `CatchAndPrintStackTrace`,
`InterruptedExceptionSwallowed`, `ReturnValueIgnored`, `CheckReturnValue`,
`FutureReturnValueIgnored`, `ReferenceEquality`, `UnusedVariable`,
`UnusedMethod`, `MissingOverride`, `MissingCasesInEnumSwitch`,
`StringSplitter`, `DefaultCharset`, `JdkObsolete`, `JavaUtilDate`,
`FieldCanBeFinal` and `ThrowSpecificExceptions`.

To turn off one check on one target, add it to `javacopts`. Your options come
last, so they win:

```python
java_library(
    name = "legacy",
    srcs = ["Legacy.java"],
    javacopts = ["-Xep:ThrowSpecificExceptions:OFF"],
)
```

A `javac` warning is turned off the same way. `-Xlint:-restricted` allows
`System.loadLibrary`, for code that calls native methods.

`pmd` takes a ruleset for one target instead. Copy the shipped
[`config.xml`](https://github.com/devhusdk/rules_dx/blob/main/core/quality/configs/pmd/config.xml)
to `pmd_jni.xml` next to your `BUILD.bazel`. In the category of each rule you
want off, add a line such as `<exclude name="AvoidUsingNativeCode" />`. Then list
the ruleset in the `aspect_hints` of the target. Every other rule stays on:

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

On one target, set `warnings_as_errors = False` to drop `-Werror` and report
every Error Prone check as a warning.

## JDK

Builds, tests and `java_binary` programs run on Eclipse Temurin 25. Windows on
Arm uses Azul Zulu 25, because Temurin has no build for it.

### Compile for Java 17

The preset compiles Java at language level 17, which is
`--java_language_version=17`. At that level your `java_*` targets, and the Java
sources of your `kotlin_*` and `scala_*` targets, compile with `--release 17`,
as Maven does with its `release` setting. A newer JDK API is an error. Code
that uses `sun.misc.Unsafe` or `sun.reflect` compiles.

These compile with `-source 17 -target 17` instead, so they can also call newer
JDK APIs:

- A target whose `javacopts` have `--add-exports`, `--add-reads` or
  `--patch-module`, or whose `javac_opts` set `add_exports`, because `javac`
  refuses them with `--release`.
- A target built for Android, or one that sets `bootclasspath`.
- Java targets that are not `java_*`, `kotlin_*` or `scala_*`.

### Add a root certificate

Temurin trusts the root certificates of Mozilla's list. It leaves out some old
ones, such as `DigiCert Global Root CA`. If a program fails with
`unable to find valid certification path`, add the missing root to a copy of a
JDK's trust store:

```bash
cp "$JAVA_HOME/lib/security/cacerts" truststore.p12
keytool -importcert -alias my-root -file my-root.pem -keystore truststore.p12 -storepass changeit
```

Then point the program at the copy:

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

The path works with `bazel run` and in tests. If you start the program from
another directory, set an absolute path.

### Use another JDK

Add one of these lines to `.bazelrc`. The first downloads Azul Zulu 21, the
second takes the JDK in `JAVA_HOME`:

```text
build --java_runtime_version=remotejdk_21
build --java_runtime_version=local_jdk
```

## Bench and fuzz

`java_bench` runs JMH benchmarks for `dx bench`. rules_dx brings JMH, so you
add no Maven entries.

```python
load("@rules_dx//java:defs.bzl", "java_bench")

java_bench(
    name = "sum_bench",
    srcs = ["Sum.java"],
)
```

The test is tagged `dx-bench` and runs with your other tests. It writes
`dx-bench.json` with one row per `@Benchmark` method. Under `dx bench`, each
benchmark runs one warmup and three measured iterations of 200 ms in the test
JVM, without forking. Under `dx test`, each benchmark runs once, to prove that
it works. A benchmark that throws fails the test.

`size`, `timeout`, `args`, `env`, `flaky`, `jvm_flags`, `data` and
`visibility` go to the test. The other attributes go to the library that
compiles `srcs`. `tags` and `target_compatible_with` go to both.

`kotlin_bench` from `@rules_dx//kotlin:defs.bzl` and `scala_bench` from
`@rules_dx//scala:defs.bzl` take Kotlin and Scala sources the same way.

## Platforms

See the [support matrix](https://devhusdk.github.io/rules_dx/docs/support-matrix.html).
