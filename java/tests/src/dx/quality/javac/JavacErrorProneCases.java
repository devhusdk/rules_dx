package dx.quality.javac;

import static dx.quality.checktest.CheckTestSupport.EXIT_FAILED;
import static dx.quality.checktest.CheckTestSupport.EXIT_OK;
import static dx.quality.checktest.CheckTestSupport.NO_DIAGNOSTICS;
import static dx.quality.checktest.CheckTestSupport.SOURCE;
import static dx.quality.checktest.CheckTestSupport.expect;
import static dx.quality.checktest.CheckTestSupport.write;
import static dx.quality.checktest.CompilerChecks.runfile;

import dx.quality.worker.CompilerLoader;
import java.io.IOException;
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

/** Error Prone cases of {@link JavacCheckTest}. */
final class JavacErrorProneCases {
  /** A check the shipped config turns on. */
  private static final Pattern ENABLED_CHECK = Pattern.compile("-Xep:(\\w+):WARN");

  /** The flag that turns warnings into errors. */
  private static final String WERROR = "-Werror";

  /** The request line prefix of one annotation processor jar. */
  private static final String PROCESSORPATH = "processorpath=";

  private JavacErrorProneCases() {}

  private static String errorProneCheck(final Path source, final List<String> javacopts)
      throws IOException {
    return errorProneCheck(List.of(source), javacopts);
  }

  private static String errorProneCheck(final List<Path> sources, final List<String> javacopts)
      throws IOException {
    final List<String> request = new ArrayList<>();
    for (final Path source : sources) {
      request.add(SOURCE + source);
    }
    for (final String option : javacopts) {
      request.add("javacopt=" + option);
    }
    request.add(PROCESSORPATH + runfile("ERROR_PRONE_JAR"));
    request.add(PROCESSORPATH + runfile("ERROR_PRONE_DATAFLOW_JAR"));
    request.add("errorprone=" + runfile("ERROR_PRONE_CONFIG"));
    return JavacCheck.check(request);
  }

  /** Error Prone: the shipped config fails real bugs and warning-level checks. */
  static void errorProne(final Path dir) throws IOException {
    final Path clean =
        write(
            dir,
            "ep_clean/p/Clean.java",
            "package p;\nfinal class Clean {\n  int f() {\n    return 1;\n  }\n}\n");
    String log = errorProneCheck(clean, List.of(WERROR));
    expect(log.contains(EXIT_OK), "Error Prone accepts clean code", log);
    expect(log.contains(NO_DIAGNOSTICS), "Error Prone is silent on clean code", log);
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
      log = errorProneCheck(source, List.of(WERROR));
      expect(log.contains(EXIT_FAILED), "Error Prone fails " + row[2], log);
      expect(log.contains(row[2]), "Error Prone reports " + row[2], log);
    }
  }

  /** A check aimed at a library reports once that library is on the source path. */
  static void errorProneLibraryCheck(final Path dir) throws IOException {
    final Path stub =
        write(
            dir,
            "ep_library/javax/inject/Inject.java",
            "package javax.inject;\npublic @interface Inject {}\n");
    final Path source =
        write(
            dir,
            "ep_library/p/Injected.java",
            """
            package p;
            import javax.inject.Inject;
            final class Injected {
              @Inject
              public Injected() {}
            }
            """);
    final String log = errorProneCheck(List.of(stub, source), List.of(WERROR));
    expect(log.contains(EXIT_FAILED), "Error Prone fails UnnecessarilyVisible", log);
    expect(log.contains("UnnecessarilyVisible"), "Error Prone reports UnnecessarilyVisible", log);
  }

  static void errorProneMockitoFinals(final Path dir) throws IOException {
    final Path stubbing =
        write(
            dir,
            "ep_mockito/org/mockito/stubbing/OngoingStubbing.java",
            "package org.mockito.stubbing;\npublic interface OngoingStubbing<T> {}\n");
    final Path runWith =
        write(
            dir,
            "ep_mockito/org/junit/runner/RunWith.java",
            """
            package org.junit.runner;
            import java.lang.annotation.Retention;
            import java.lang.annotation.RetentionPolicy;
            @Retention(RetentionPolicy.RUNTIME)
            public @interface RunWith {
              Class<?> value();
            }
            """);
    final Path junit4 =
        write(
            dir,
            "ep_mockito/org/junit/runners/JUnit4.java",
            "package org.junit.runners;\npublic final class JUnit4 {}\n");
    final Path mockAnnotation =
        write(
            dir,
            "ep_mockito/org/mockito/Mock.java",
            """
            package org.mockito;
            import java.lang.annotation.Retention;
            import java.lang.annotation.RetentionPolicy;
            @Retention(RetentionPolicy.RUNTIME)
            public @interface Mock {}
            """);
    final Path mockito =
        write(
            dir,
            "ep_mockito/org/mockito/Mockito.java",
            """
            package org.mockito;
            import org.mockito.stubbing.OngoingStubbing;
            public final class Mockito {
              private Mockito() {}
              public static <T> T mock(final Class<T> type) {
                throw new UnsupportedOperationException(type.getName());
              }
              public static <T> OngoingStubbing<T> when(final T call) {
                throw new UnsupportedOperationException(String.valueOf(call));
              }
            }
            """);
    final Path source =
        write(
            dir,
            "ep_mockito/p/Mocked.java",
            """
            package p;
            import org.mockito.Mock;
            import org.junit.runner.RunWith;
            import org.junit.runners.JUnit4;
            import org.mockito.Mockito;
            @RunWith(JUnit4.class)
            final class Mocked {
              @Mock Sealed field;
              static final class Sealed {
                final int value() {
                  return 1;
                }
              }
              Object stub() {
                final Sealed sealed = Mockito.mock(Sealed.class);
                return Mockito.when(sealed.value());
              }
            }
            """);
    final List<Path> sources = List.of(stubbing, runWith, junit4, mockAnnotation, mockito, source);
    final List<String> checks = List.of("CannotMockFinalClass", "CannotMockMethod");
    String log =
        errorProneCheck(
            sources, List.of("-Xep:CannotMockFinalClass:WARN", "-Xep:CannotMockMethod:WARN"));
    for (final String check : checks) {
      expect(log.contains(check), "the fixture trips " + check + " when enabled", log);
    }
    log = errorProneCheck(sources, List.of(WERROR));
    for (final String check : checks) {
      expect(!log.contains(check), "the shipped config leaves " + check + " off", log);
    }
  }

  static void errorProneConsumerFlags(final Path dir) throws IOException {
    final Path style =
        write(
            dir,
            "ep_off/p/Style.java",
            "package p;\nfinal class Style {\n  void f(boolean b) {\n    if (b) return;\n  }\n}\n");
    String log = errorProneCheck(style, List.of("-Xep:MissingBraces:OFF", WERROR));
    expect(log.contains(EXIT_OK), "a consumer -Xep:Check:OFF is respected", log);
    log = errorProneCheck(style, List.of("-Xep:MissingBraces:ERROR"));
    expect(log.contains(EXIT_FAILED), "a consumer -Xep:Check:ERROR is respected", log);
  }

  /** A dataflow-based check needs the dataflow jar on the processor path or javac crashes. */
  static void errorProneDataflowCheck(final Path dir) throws IOException {
    final Path nulls =
        write(
            dir,
            "ep_dataflow/p/Nulls.java",
            """
            package p;
            final class Nulls {
              int f(boolean b) {
                return (b ? null : "s").length();
              }
              String g(boolean b) {
                String s = b ? null : "s";
                return s;
              }
            }
            """);
    final String log = errorProneCheck(nulls, List.of(WERROR));
    expect(!log.contains("error.prone.crash"), "dataflow checks do not crash javac", log);
    expect(log.contains(EXIT_FAILED), "the dataflow finding fails the build", log);
    expect(log.contains("DereferenceWithNullBranch"), "the dataflow check reports", log);
  }

  /** An old Guava on a consumer's processor path must not shadow the one Error Prone brings. */
  static void errorProneBeforeConsumerProcessors(final Path dir) throws IOException {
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
                SOURCE + clean,
                PROCESSORPATH + runfile("ERROR_PRONE_JAR"),
                PROCESSORPATH + runfile("ERROR_PRONE_DATAFLOW_JAR"),
                PROCESSORPATH + jar,
                "errorprone=" + runfile("ERROR_PRONE_CONFIG")));
    expect(log.contains(EXIT_OK), "Error Prone runs ahead of an old Guava", log);
    expect(log.contains(NO_DIAGNOSTICS), "no crash diagnostics", log);
  }

  /** The config names every off-by-default check of the pinned Error Prone: enabled or excluded. */
  static void errorProneConfigAccountsForEveryCheck() throws IOException {
    final Set<String> disabled = new TreeSet<>();
    try {
      final Class<?> suppliers =
          CompilerLoader.get(List.of(runfile("ERROR_PRONE_JAR")))
              .loadClass("com.google.errorprone.scanner.BuiltInCheckerSuppliers");
      for (final Object info : (Iterable<?>) suppliers.getField("DISABLED_CHECKS").get(null)) {
        disabled.add((String) info.getClass().getMethod("canonicalName").invoke(info));
      }
    } catch (ReflectiveOperationException err) {
      throw new IllegalStateException(err);
    }
    final Set<String> enabled = new TreeSet<>();
    for (final String line : Files.readAllLines(Path.of(runfile("ERROR_PRONE_CONFIG")))) {
      final Matcher flag = ENABLED_CHECK.matcher(line);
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
}
