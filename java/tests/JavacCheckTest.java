package dx.quality.javac;

import static dx.quality.checktest.CheckTestSupport.expect;
import static dx.quality.checktest.CheckTestSupport.write;
import static dx.quality.checktest.CheckTestSupport.writeSrcjar;

import dx.quality.checktest.CheckTestSupport;
import java.io.IOException;
import java.net.URL;
import java.net.URLClassLoader;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.Set;
import java.util.TreeSet;
import java.util.jar.JarEntry;
import java.util.jar.JarOutputStream;
import java.util.regex.Matcher;
import java.util.regex.Pattern;
import javax.tools.ToolProvider;

/** Self-checking test for {@link JavacCheck}; exits non-zero on the first failed expectation. */
public final class JavacCheckTest {
  private JavacCheckTest() {}

  /** Runs the program. */
  public static void main(final String[] args) throws IOException {
    final Path dir = Files.createTempDirectory("javac_check_test");
    CheckTestSupport.runShard(
        () -> clean(dir),
        () -> strictFlags(dir),
        () -> typeError(dir),
        () -> werror(dir),
        () -> unmatchedProcessorOption(dir),
        () -> sourceTarget(dir),
        () -> srcjar(dir),
        () -> sorted(dir),
        () -> errorProne(dir),
        () -> errorProneLibraryCheck(dir),
        () -> errorProneConsumerFlags(dir),
        () -> errorProneMockitoFinals(dir),
        () -> errorProneDataflowCheck(dir),
        JavacCheckTest::errorProneConfigAccountsForEveryCheck,
        () -> errorProneBeforeConsumerProcessors(dir));
    System.out.println("ok");
  }

  private static void strictFlags(final Path dir) throws IOException {
    CheckTestSupport.strictFlagsCheck(
        request -> {
          try {
            return JavacCheck.check(request);
          } catch (IOException err) {
            throw new IllegalStateException(err);
          }
        },
        "javacopt",
        dir,
        "java",
        "class Clean { int f() { return 1; } }\n",
        "import java.util.*;\nclass Dirty { List l = new ArrayList(); }\n",
        "compiler.warn.raw.class.use");
  }

  private static String errorProneCheck(
      final Path source, final boolean werror, final List<String> javacopts) throws IOException {
    return errorProneCheck(List.of(source), werror, javacopts);
  }

  private static String errorProneCheck(
      final List<Path> sources, final boolean werror, final List<String> javacopts)
      throws IOException {
    final List<String> request = new ArrayList<>();
    for (final Path source : sources) {
      request.add("source=" + source);
    }
    for (final String option : javacopts) {
      request.add("javacopt=" + option);
    }
    request.add("processorpath=" + runfile("ERROR_PRONE_JAR"));
    request.add("processorpath=" + runfile("ERROR_PRONE_DATAFLOW_JAR"));
    request.add("errorprone=" + runfile("ERROR_PRONE_CONFIG"));
    if (werror) {
      request.add("javacopt=-Werror");
    }
    return JavacCheck.check(request);
  }

  private static String runfile(final String variable) {
    return Path.of(System.getenv("TEST_SRCDIR"), System.getenv(variable)).toString();
  }

  /** Error Prone: the shipped config fails real bugs and warning-level checks. */
  private static void errorProne(final Path dir) throws IOException {
    final Path clean =
        write(
            dir,
            "ep_clean/p/Clean.java",
            "package p;\nfinal class Clean {\n  int f() {\n    return 1;\n  }\n}\n");
    String log = errorProneCheck(clean, true, List.of());
    expect(log.contains("\"exit\":0"), "Error Prone accepts clean code", log);
    expect(log.contains("\"diagnostics\":[]"), "Error Prone is silent on clean code", log);
    final String[][] cases = {
      {"bug", "void f() {\n    \"s\".trim();\n  }", "ReturnValueIgnored"},
      {"style", "void f(boolean b) {\n    if (b) return;\n  }", "MissingBraces"},
    };
    for (final String[] row : cases) {
      final Path source =
          write(
              dir,
              "ep_" + row[0] + "/p/Dirty.java",
              "package p;\nfinal class Dirty {\n  " + row[1] + "\n}\n");
      log = errorProneCheck(source, true, List.of());
      expect(log.contains("\"exit\":1"), "Error Prone fails " + row[2], log);
      expect(log.contains(row[2]), "Error Prone reports " + row[2], log);
    }
  }

  /** A check aimed at a library reports once that library is on the source path. */
  private static void errorProneLibraryCheck(final Path dir) throws IOException {
    final Path stub =
        write(
            dir,
            "ep_library/javax/inject/Inject.java",
            "package javax.inject;\npublic @interface Inject {}\n");
    final Path source =
        write(
            dir,
            "ep_library/p/Injected.java",
            "package p;\n"
                + "import javax.inject.Inject;\n"
                + "final class Injected {\n"
                + "  @Inject\n"
                + "  public Injected() {}\n"
                + "}\n");
    final String log = errorProneCheck(List.of(stub, source), true, List.of());
    expect(log.contains("\"exit\":1"), "Error Prone fails UnnecessarilyVisible", log);
    expect(log.contains("UnnecessarilyVisible"), "Error Prone reports UnnecessarilyVisible", log);
  }

  private static void errorProneMockitoFinals(final Path dir) throws IOException {
    final Path stubbing =
        write(
            dir,
            "ep_mockito/org/mockito/stubbing/OngoingStubbing.java",
            "package org.mockito.stubbing;\npublic interface OngoingStubbing<T> {}\n");
    final Path runWith =
        write(
            dir,
            "ep_mockito/org/junit/runner/RunWith.java",
            "package org.junit.runner;\n"
                + "import java.lang.annotation.Retention;\n"
                + "import java.lang.annotation.RetentionPolicy;\n"
                + "@Retention(RetentionPolicy.RUNTIME)\n"
                + "public @interface RunWith {\n"
                + "  Class<?> value();\n"
                + "}\n");
    final Path junit4 =
        write(
            dir,
            "ep_mockito/org/junit/runners/JUnit4.java",
            "package org.junit.runners;\npublic final class JUnit4 {}\n");
    final Path mockAnnotation =
        write(
            dir,
            "ep_mockito/org/mockito/Mock.java",
            "package org.mockito;\n"
                + "import java.lang.annotation.Retention;\n"
                + "import java.lang.annotation.RetentionPolicy;\n"
                + "@Retention(RetentionPolicy.RUNTIME)\n"
                + "public @interface Mock {}\n");
    final Path mockito =
        write(
            dir,
            "ep_mockito/org/mockito/Mockito.java",
            "package org.mockito;\n"
                + "import org.mockito.stubbing.OngoingStubbing;\n"
                + "public final class Mockito {\n"
                + "  private Mockito() {}\n"
                + "  public static <T> T mock(final Class<T> type) {\n"
                + "    throw new UnsupportedOperationException(type.getName());\n"
                + "  }\n"
                + "  public static <T> OngoingStubbing<T> when(final T call) {\n"
                + "    throw new UnsupportedOperationException(String.valueOf(call));\n"
                + "  }\n"
                + "}\n");
    final Path source =
        write(
            dir,
            "ep_mockito/p/Mocked.java",
            "package p;\n"
                + "import org.mockito.Mock;\n"
                + "import org.junit.runner.RunWith;\n"
                + "import org.junit.runners.JUnit4;\n"
                + "import org.mockito.Mockito;\n"
                + "@RunWith(JUnit4.class)\n"
                + "final class Mocked {\n"
                + "  @Mock Sealed field;\n"
                + "  static final class Sealed {\n"
                + "    final int value() {\n"
                + "      return 1;\n"
                + "    }\n"
                + "  }\n"
                + "  Object stub() {\n"
                + "    final Sealed sealed = Mockito.mock(Sealed.class);\n"
                + "    return Mockito.when(sealed.value());\n"
                + "  }\n"
                + "}\n");
    final List<Path> sources = List.of(stubbing, runWith, junit4, mockAnnotation, mockito, source);
    final List<String> checks = List.of("CannotMockFinalClass", "CannotMockMethod");
    String log =
        errorProneCheck(
            sources,
            false,
            List.of("-Xep:CannotMockFinalClass:WARN", "-Xep:CannotMockMethod:WARN"));
    for (final String check : checks) {
      expect(log.contains(check), "the fixture trips " + check + " when enabled", log);
    }
    log = errorProneCheck(sources, true, List.of());
    for (final String check : checks) {
      expect(!log.contains(check), "the shipped config leaves " + check + " off", log);
    }
  }

  private static void errorProneConsumerFlags(final Path dir) throws IOException {
    final Path style =
        write(
            dir,
            "ep_off/p/Style.java",
            "package p;\nfinal class Style {\n  void f(boolean b) {\n    if (b) return;\n  }\n}\n");
    String log = errorProneCheck(style, true, List.of("-Xep:MissingBraces:OFF"));
    expect(log.contains("\"exit\":0"), "a consumer -Xep:Check:OFF is respected", log);
    log = errorProneCheck(style, false, List.of("-Xep:MissingBraces:ERROR"));
    expect(log.contains("\"exit\":1"), "a consumer -Xep:Check:ERROR is respected", log);
  }

  /** A dataflow-based check needs the dataflow jar on the processor path or javac crashes. */
  private static void errorProneDataflowCheck(final Path dir) throws IOException {
    final Path nulls =
        write(
            dir,
            "ep_dataflow/p/Nulls.java",
            "package p;\n"
                + "final class Nulls {\n"
                + "  int f(boolean b) {\n"
                + "    return (b ? null : \"s\").length();\n"
                + "  }\n"
                + "  String g(boolean b) {\n"
                + "    String s = b ? null : \"s\";\n"
                + "    return s;\n"
                + "  }\n"
                + "}\n");
    final String log = errorProneCheck(nulls, true, List.of());
    expect(!log.contains("error.prone.crash"), "dataflow checks do not crash javac", log);
    expect(log.contains("\"exit\":1"), "the dataflow finding fails the build", log);
    expect(log.contains("DereferenceWithNullBranch"), "the dataflow check reports", log);
  }

  /** An old Guava on a consumer's processor path must not shadow the one Error Prone brings. */
  private static void errorProneBeforeConsumerProcessors(final Path dir) throws IOException {
    final Path stub =
        write(
            dir,
            "old_guava/com/google/common/collect/ImmutableList.java",
            "package com.google.common.collect;\npublic final class ImmutableList {}\n");
    final Path classes = Files.createDirectories(dir.resolve("old_guava_classes"));
    final int status =
        ToolProvider.getSystemJavaCompiler()
            .run(null, null, null, "-d", classes.toString(), stub.toString());
    expect(status == 0, "the stub Guava compiles", String.valueOf(status));
    final Path jar = dir.resolve("old_guava.jar");
    try (JarOutputStream out = new JarOutputStream(Files.newOutputStream(jar))) {
      out.putNextEntry(new JarEntry("com/google/common/collect/ImmutableList.class"));
      out.write(
          Files.readAllBytes(classes.resolve("com/google/common/collect/ImmutableList.class")));
      out.closeEntry();
    }
    final Path clean =
        write(
            dir,
            "ep_old/p/Clean.java",
            "package p;\nfinal class Clean {\n  int f() {\n    return 1;\n  }\n}\n");
    final String log =
        JavacCheck.check(
            List.of(
                "source=" + clean,
                "processorpath=" + runfile("ERROR_PRONE_JAR"),
                "processorpath=" + runfile("ERROR_PRONE_DATAFLOW_JAR"),
                "processorpath=" + jar,
                "errorprone=" + runfile("ERROR_PRONE_CONFIG")));
    expect(log.contains("\"exit\":0"), "Error Prone runs ahead of an old Guava", log);
    expect(log.contains("\"diagnostics\":[]"), "no crash diagnostics", log);
  }

  /** The config names every off-by-default check of the pinned Error Prone: enabled or excluded. */
  private static void errorProneConfigAccountsForEveryCheck() throws IOException {
    final Set<String> disabled = new TreeSet<>();
    try (URLClassLoader loader =
        new URLClassLoader(
            new URL[] {Path.of(runfile("ERROR_PRONE_JAR")).toUri().toURL()},
            ClassLoader.getPlatformClassLoader())) {
      final Class<?> suppliers =
          loader.loadClass("com.google.errorprone.scanner.BuiltInCheckerSuppliers");
      for (final Object info : (Iterable<?>) suppliers.getField("DISABLED_CHECKS").get(null)) {
        disabled.add((String) info.getClass().getMethod("canonicalName").invoke(info));
      }
    } catch (ReflectiveOperationException err) {
      throw new IllegalStateException(err);
    }
    final Set<String> enabled = new TreeSet<>();
    for (final String line : Files.readAllLines(Path.of(runfile("ERROR_PRONE_CONFIG")))) {
      final Matcher flag = Pattern.compile("-Xep:(\\w+):WARN").matcher(line);
      if (flag.matches()) {
        enabled.add(flag.group(1));
      }
    }
    final Set<String> excluded = new TreeSet<>();
    for (final String line : Files.readAllLines(Path.of(runfile("ERROR_PRONE_EXCLUDED")))) {
      final int colon = line.indexOf(": ");
      expect(colon > 0 && line.length() > colon + 2, "an exclusion has a reason", line);
      excluded.add(line.substring(0, colon));
    }
    final Set<String> overlap = new TreeSet<>(enabled);
    overlap.retainAll(excluded);
    expect(overlap.isEmpty(), "no check is both enabled and excluded", overlap.toString());
    final Set<String> missing = new TreeSet<>(disabled);
    missing.removeAll(enabled);
    missing.removeAll(excluded);
    expect(
        missing.isEmpty(), "every off-by-default check is enabled or excluded", missing.toString());
    final Set<String> unknown = new TreeSet<>(enabled);
    unknown.addAll(excluded);
    unknown.removeAll(disabled);
    expect(unknown.isEmpty(), "strict names only off-by-default checks", unknown.toString());
  }

  private static void clean(final Path dir) throws IOException {
    final Path source = write(dir, "clean/A.java", "class A { int f() { return 1; } }\n");
    final String log = JavacCheck.check(List.of("source=" + source));
    expect(log.contains("\"exit\":0"), "clean exits 0", log);
    expect(log.contains("\"diagnostics\":[]"), "clean has no diagnostics", log);
  }

  private static void typeError(final Path dir) throws IOException {
    final Path source = write(dir, "err/B.java", "class B {\n  int f() { return \"s\"; }\n}\n");
    final String log = JavacCheck.check(List.of("source=" + source));
    expect(log.contains("\"exit\":1"), "error exits 1", log);
    expect(log.contains("\"line\":2"), "error is on line 2", log);
    expect(log.contains("\"severity\":\"error\""), "severity error", log);
    expect(log.contains("compiler.err.prob.found.req"), "error code", log);
    expect(
        log.contains(source.toString().replace('\\', '/')), "file is the path javac received", log);
  }

  private static void werror(final Path dir) throws IOException {
    final Path source =
        write(dir, "werror/C.java", "import java.util.*;\nclass C { List l = new ArrayList(); }\n");
    final String log =
        JavacCheck.check(List.of("source=" + source, "javacopt=-Xlint:all", "javacopt=-Werror"));
    expect(log.contains("\"exit\":1"), "werror exits 1", log);
    expect(log.contains("\"severity\":\"warning\""), "warning kept", log);
    expect(log.contains("compiler.err.warnings.and.werror"), "unlocated werror error", log);
  }

  private static void unmatchedProcessorOption(final Path dir) throws IOException {
    final Path processor =
        write(
            dir,
            "proc/src/p/Proc.java",
            "package p;\n"
                + "import java.util.Set;\n"
                + "import javax.annotation.processing.*;\n"
                + "import javax.lang.model.SourceVersion;\n"
                + "import javax.lang.model.element.TypeElement;\n"
                + "@SupportedAnnotationTypes(\"p.Marker\")\n"
                + "@SupportedOptions(\"p.option\")\n"
                + "public final class Proc extends AbstractProcessor {\n"
                + "  @Override public SourceVersion getSupportedSourceVersion() {\n"
                + "    return SourceVersion.latestSupported();\n"
                + "  }\n"
                + "  @Override public boolean process(\n"
                + "      Set<? extends TypeElement> annotations, RoundEnvironment round) {\n"
                + "    return false;\n"
                + "  }\n"
                + "}\n");
    final Path classes = Files.createDirectories(dir.resolve("proc/classes"));
    final int built =
        ToolProvider.getSystemJavaCompiler()
            .run(null, null, null, "-d", classes.toString(), processor.toString());
    expect(built == 0, "the test processor compiles", "");
    final Path source = write(dir, "proc/F.java", "class F { int f() { return 1; } }\n");
    final String log =
        JavacCheck.check(
            List.of(
                "source=" + source,
                "processorpath=" + classes,
                "processor=p.Proc",
                "javacopt=-Ap.option=",
                "javacopt=-Xlint:all",
                "javacopt=-Werror"));
    expect(log.contains("\"exit\":0"), "an unused processor option exits 0", log);
    expect(log.contains("\"diagnostics\":[]"), "an unused processor option is no finding", log);
  }

  private static void sourceTarget(final Path dir) throws IOException {
    final Path source = write(dir, "st/E.java", "class E { int f() { return 1; } }\n");
    final String log =
        JavacCheck.check(
            List.of(
                "source=" + source,
                "javacopt=-source",
                "javacopt=17",
                "javacopt=-target",
                "javacopt=17"));
    expect(log.contains("\"exit\":0"), "-source/-target 17 exits 0", log);
  }

  private static void srcjar(final Path dir) throws IOException {
    final Path jar =
        writeSrcjar(dir, "p/D.java", "package p;\nclass D { void f() { missing(); } }\n");
    final String log = JavacCheck.check(List.of("srcjar=" + jar));
    expect(log.contains("\"exit\":1"), "srcjar error exits 1", log);
    expect(log.contains("compiler.err.cant.resolve.location.args"), "srcjar error seen", log);
    expect(log.contains("gen.srcjar!/p/D.java"), "stable srcjar name", log);
    expect(!log.contains("srcjar0"), "no temp path leaks", log);
    expect(log.equals(JavacCheck.check(List.of("srcjar=" + jar))), "srcjar deterministic", log);
    final Path tabs = write(dir, "tabs/T.java", "class T {\n\t\tint f() { return \"s\"; }\n}\n");
    final String tabLog = JavacCheck.check(List.of("source=" + tabs));
    expect(tabLog.contains("\"column\":34"), "tab column is javac's expanded column", tabLog);
  }

  private static void sorted(final Path dir) throws IOException {
    final Path zSource = write(dir, "sorted/Z.java", "class Z { void f() { zz(); } }\n");
    final Path aSource = write(dir, "sorted/A.java", "class A { void f() { aa(); } }\n");
    final String log = JavacCheck.check(List.of("source=" + zSource, "source=" + aSource));
    expect(log.indexOf("sorted/A.java") < log.indexOf("sorted/Z.java"), "sorted by file", log);
    expect(
        log.equals(JavacCheck.check(List.of("source=" + aSource, "source=" + zSource))),
        "deterministic",
        log);
  }
}
