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
import java.util.Map;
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

  /** The severity of a diagnostic that fails a build under {@link #WERROR}; a note does not. */
  private static final Pattern FAILING_SEVERITY =
      Pattern.compile("\"severity\":\"(?:error|warning)\"");

  /** The request line prefix of one annotation processor jar. */
  private static final String PROCESSORPATH = "processorpath=";

  /** The checks for mocks of final classes and methods, which the shipped config leaves off. */
  private static final List<String> MOCKITO_FINALS =
      List.of("CannotMockFinalClass", "CannotMockMethod");

  private JavacErrorProneCases() {}

  private static String errorProneCheck(
      final List<Path> sources, final List<Path> consumerProcessors, final String... javacopts)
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
    for (final Path processor : consumerProcessors) {
      request.add(PROCESSORPATH + processor);
    }
    request.add("errorprone=" + runfile("ERROR_PRONE_CONFIG"));
    return JavacCheck.check(request);
  }

  private static boolean failsUnderWerror(
      final String log, final Path source, final String check) {
    final String file = "\"" + source.toString().replace('\\', '/') + "\"";
    for (final String entry : log.split(Pattern.quote("{\"file\":"), -1)) {
      if (entry.startsWith(file)
          && entry.contains(check)
          && FAILING_SEVERITY.matcher(entry).find()) {
        return true;
      }
    }
    return false;
  }

  static void errorProneAcceptsCleanCode(final Path dir) throws IOException {
    final Path clean =
        write(
            dir,
            "ep_clean/p/Clean.java",
            "package p;\nfinal class Clean {\n  int f() {\n    return 1;\n  }\n}\n");
    final String log = errorProneCheck(List.of(clean), List.of(oldGuava(dir)), WERROR);
    expect(log.contains(EXIT_OK), "Error Prone accepts clean code ahead of an old Guava", log);
    expect(log.contains(NO_DIAGNOSTICS), "Error Prone is silent on clean code", log);
  }

  private static Path oldGuava(final Path dir) throws IOException {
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
    return jar;
  }

  static void errorProneFindings(final Path dir) throws IOException {
    final Path style = style(dir);
    final Path inject =
        write(
            dir,
            "ep/javax/inject/Inject.java",
            "package javax.inject;\npublic @interface Inject {}\n");
    final Map<Path, String> findings =
        Map.of(
            write(
                dir,
                "ep/bug/Bug.java",
                "package bug;\nfinal class Bug {\n  void f() {\n    \"s\".trim();\n  }\n}\n"),
            "ReturnValueIgnored",
            style,
            "MissingBraces",
            write(
                dir,
                "ep/nullarg/NullArg.java",
                """
                package nullarg;
                final class NullArg {
                  Object f = java.util.Optional.of(null);
                }
                """),
            "NullArgumentForNonNullParameter",
            write(
                dir,
                "ep/library/Injected.java",
                """
                package library;
                import javax.inject.Inject;
                final class Injected {
                  @Inject
                  public Injected() {}
                }
                """),
            "UnnecessarilyVisible",
            write(
                dir,
                "ep/dataflow/Nulls.java",
                """
                package dataflow;
                final class Nulls {
                  int f(boolean b) {
                    return (b ? null : "s").length();
                  }
                  String g(boolean b) {
                    String s = b ? null : "s";
                    return s;
                  }
                }
                """),
            "DereferenceWithNullBranch");
    final List<Path> mocked = mocked(dir);
    final List<Path> sources = new ArrayList<>(findings.keySet());
    sources.add(inject);
    sources.addAll(mocked);
    String log = errorProneCheck(sources, List.of(), WERROR);
    expect(log.contains(EXIT_FAILED), "Error Prone findings fail the build", log);
    expect(!log.contains("error.prone.crash"), "dataflow checks do not crash javac", log);
    for (final Map.Entry<Path, String> finding : findings.entrySet()) {
      expect(
          failsUnderWerror(log, finding.getKey(), finding.getValue()),
          "Error Prone fails " + finding.getValue(),
          log);
    }
    for (final String check : MOCKITO_FINALS) {
      expect(!log.contains(check), "the shipped config leaves " + check + " off", log);
    }
    final List<Path> flagged = new ArrayList<>(mocked);
    flagged.add(style);
    log =
        errorProneCheck(
            flagged,
            List.of(),
            "-Xep:MissingBraces:ERROR",
            "-Xep:CannotMockFinalClass:WARN",
            "-Xep:CannotMockMethod:WARN");
    expect(log.contains(EXIT_FAILED), "a consumer -Xep:Check:ERROR is respected", log);
    for (final String check : MOCKITO_FINALS) {
      expect(log.contains(check), "the fixture trips " + check + " when enabled", log);
    }
  }

  static void errorProneConsumerOff(final Path dir) throws IOException {
    final String log =
        errorProneCheck(List.of(style(dir)), List.of(), "-Xep:MissingBraces:OFF", WERROR);
    expect(log.contains(EXIT_OK), "a consumer -Xep:Check:OFF is respected", log);
  }

  private static Path style(final Path dir) throws IOException {
    return write(
        dir,
        "ep/style/Style.java",
        """
        package style;
        final class Style {
          void f(boolean b) {
            if (b) return;
          }
        }
        """);
  }

  private static List<Path> mocked(final Path dir) throws IOException {
    final Path stubbing =
        write(
            dir,
            "ep/org/mockito/stubbing/OngoingStubbing.java",
            "package org.mockito.stubbing;\npublic interface OngoingStubbing<T> {}\n");
    final Path runWith =
        write(
            dir,
            "ep/org/junit/runner/RunWith.java",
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
            "ep/org/junit/runners/JUnit4.java",
            "package org.junit.runners;\npublic final class JUnit4 {}\n");
    final Path mockAnnotation =
        write(
            dir,
            "ep/org/mockito/Mock.java",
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
            "ep/org/mockito/Mockito.java",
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
            "ep/p/Mocked.java",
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
    return List.of(stubbing, runWith, junit4, mockAnnotation, mockito, source);
  }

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
