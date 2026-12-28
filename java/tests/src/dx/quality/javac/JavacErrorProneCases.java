package dx.quality.javac;

import static dx.quality.checktest.CheckTestSupport.EXIT_FAILED;
import static dx.quality.checktest.CheckTestSupport.EXIT_OK;
import static dx.quality.checktest.CheckTestSupport.NO_DIAGNOSTICS;
import static dx.quality.checktest.CheckTestSupport.expect;
import static dx.quality.checktest.CheckTestSupport.log;
import static dx.quality.checktest.CompilerChecks.runfile;

import dx.quality.worker.CompilerLoader;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.TreeSet;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

/** Error Prone cases of {@link JavacCheckTest}. */
final class JavacErrorProneCases {
  /** A check the shipped config turns on. */
  private static final Pattern ENABLED_CHECK = Pattern.compile("-Xep:(\\w+):WARN");

  /** The severity of a diagnostic that fails a build under -Werror; a note does not. */
  private static final Pattern FAILING_SEVERITY =
      Pattern.compile("\"severity\":\"(?:error|warning)\"");

  /** The checks for mocks of final classes and methods, which the shipped config leaves off. */
  private static final List<String> MOCKITO_FINALS =
      List.of("CannotMockFinalClass", "CannotMockMethod");

  private JavacErrorProneCases() {}

  private static boolean failsUnderWerror(
      final String log, final String source, final String check) {
    final Pattern file =
        Pattern.compile("\"bazel-out/[^\"]*/error_prone_findings/" + Pattern.quote(source) + "\"");
    for (final String entry : log.split(Pattern.quote("{\"file\":"), -1)) {
      if (file.matcher(entry).lookingAt()
          && entry.contains(check)
          && FAILING_SEVERITY.matcher(entry).find()) {
        return true;
      }
    }
    return false;
  }

  static void acceptsCleanCode() throws IOException {
    final String log = log("error_prone_clean");
    expect(log.contains(EXIT_OK), "Error Prone accepts clean code ahead of an old Guava", log);
    expect(log.contains(NO_DIAGNOSTICS), "Error Prone is silent on clean code", log);
  }

  static void acceptsRelease() throws IOException {
    final String log = log("error_prone_release");
    expect(log.contains(EXIT_OK), "--release works with Error Prone", log);
  }

  static void findings() throws IOException {
    final String log = log("error_prone_findings");
    expect(log.contains(EXIT_FAILED), "Error Prone findings fail the build", log);
    expect(!log.contains("error.prone.crash"), "dataflow checks do not crash javac", log);
    final Map<String, String> checks =
        Map.of(
            "bug/Bug.java", "ReturnValueIgnored",
            "dataflow/Nulls.java", "DereferenceWithNullBranch",
            "library/Injected.java", "UnnecessarilyVisible",
            "nullarg/NullArg.java", "NullArgumentForNonNullParameter",
            "style/Style.java", "MissingBraces");
    for (final Map.Entry<String, String> finding : checks.entrySet()) {
      expect(
          failsUnderWerror(log, finding.getKey(), finding.getValue()),
          "Error Prone fails " + finding.getValue(),
          log);
    }
    for (final String check : MOCKITO_FINALS) {
      expect(!log.contains(check), "the shipped config leaves " + check + " off", log);
    }
  }

  static void consumerEnabled() throws IOException {
    final String log = log("error_prone_enabled");
    expect(log.contains(EXIT_FAILED), "a consumer -Xep:Check:ERROR is respected", log);
    for (final String check : MOCKITO_FINALS) {
      expect(log.contains(check), "the fixture trips " + check + " when enabled", log);
    }
  }

  static void consumerOff() throws IOException {
    final String log = log("error_prone_off");
    expect(log.contains(EXIT_OK), "a consumer -Xep:Check:OFF is respected", log);
  }

  static void configAccountsForEveryCheck() throws IOException {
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
