# Java

This directory helps you build, run and test Java code with rules_dx.

Load its rules in a `BUILD.bazel` file, the file that declares what Bazel
builds, from `@rules_dx//java:defs.bzl`.
`extensions.bzl` holds the module extension: the part you call from
`MODULE.bazel` to set up toolchains and dependencies.
The tests live in `tests/`. The [Java page](https://devhusdk.github.io/rules_dx/docs/languages/java.html) shows
setup, every rule and the tools dx runs.

Run the Java tests from a rules_dx checkout:

```sh
dx test //java/...
```

## Dependencies

List your Maven artifacts in `libs.versions.toml` at the root:

```toml
[libraries]
guava = "com.google.guava:guava:33.4.0-jre"
```

Then run `dx generate --apply`. It writes `maven_install.json`, adds the
`@maven` hub to `MODULE.bazel` and fills in the `deps` of your targets. A hub
is one Bazel repository that holds a target for every locked artifact.

Each artifact is the label `@maven//:<group>_<artifact>`, with dots and dashes
turned into underscores, for example `@maven//:com_google_guava_guava`. If you
already pin a `maven_install.json` with rules_jvm_external, `dx generate`
reads that one.

### Writing targets

Warnings fail the build unless a target turns that off.

`java_binary` and `java_test` work out `main_class` and `test_class` from the
sources and the package path. Set them to override. Without `srcs`, or with
`srcs` in a `select()`, the class comes from the package path. When the
package path has no Java root, the build fails and asks you to set
`main_class` or `test_class`.

### gRPC

`java_grpc_library` from grpc-java runs the `protoc-gen-grpc-java` release
binary pinned in `java/pins.json` and the downloaded protoc, so a build
compiles neither of them from source. On Linux the plugin loads libstdc++ and
libgcc_s from pinned Ubuntu 22.04 packages; only glibc 2.34 or newer comes
from the host. Windows on Arm runs the x86_64 plugin.

## Quality

| Check | Default tools |
| --- | --- |
| Format | `google_java_format` |
| Lint | `pmd`, `spotbugs`, `typos` |
| Typecheck | `javac` |

`pmd` reads a ruleset bound with `dx_tool_config(tool = "pmd")`. Without one, it reports unused
private methods, fields, locals, parameters and assignments as info. See the
[quality config table](https://github.com/devhusdk/rules_dx/blob/main/docs/cli/commands/quality.md).

### Shipped config

| `javac` | `pmd` | `spotbugs` |
| --- | --- | --- |
| Compile flags above plus `-Xlint:all,-processing,-serial` and `-Werror`. Error Prone reports its warnings and a chosen list of off-by-default checks as warnings, and `-Werror` makes them fail the build | Every rule in every PMD category except `AtLeastOneConstructor`, `OnlyOneReturn` (forbids early returns), `LocalVariableDeclarationShouldBeAtStartOfBlock` (contradicts `PrematureDeclaration`), `LoosePackageCoupling` (needs a package list) and `WrongTestAnnotation` (by default it accepts only JUnit Jupiter) | Every rank and confidence, with maximum analysis effort |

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
`FutureReturnValueIgnored`, `ReferenceEquality`, `UnusedVariable` and
`UnusedMethod`.

On one target, set `warnings_as_errors = False` to drop `-Werror` and report
those checks as warnings. To do it for the whole repository, add this line to
`.bazelrc`:

```text
common --@rules_dx//config:warnings_as_errors=false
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
`dx-bench.json` with one row per `@Benchmark` method. Each benchmark runs one
warmup and three measured iterations of 200 ms in the test JVM, without
forking.

`size`, `timeout`, `args`, `env`, `flaky`, `jvm_flags`, `data` and
`visibility` go to the test. The other attributes go to the library that
compiles `srcs`. `tags` and `target_compatible_with` go to both.

`kotlin_bench` from `@rules_dx//kotlin:defs.bzl` and `scala_bench` from
`@rules_dx//scala:defs.bzl` take Kotlin and Scala sources the same way.

## Platforms

See the [support matrix](https://devhusdk.github.io/rules_dx/docs/support-matrix.html).
