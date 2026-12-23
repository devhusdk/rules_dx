package dx.quality.scalac;

import static dx.quality.checktest.CheckTestSupport.EXIT_FAILED;
import static dx.quality.checktest.CheckTestSupport.EXIT_OK;
import static dx.quality.checktest.CheckTestSupport.NO_DIAGNOSTICS;
import static dx.quality.checktest.CheckTestSupport.expect;
import static dx.quality.checktest.CheckTestSupport.log;
import static dx.quality.checktest.CheckTestSupport.namesRelative;
import static dx.quality.checktest.CheckTestSupport.occurrences;

import dx.quality.checktest.CompilerChecks;
import java.io.IOException;
import java.util.ArrayList;
import java.util.List;

/** The cases whose logs must be the same for both Scala compilers. */
final class ScalaCheckLogs {
  /** A compiler line, so that a request fails for no other reason than the one under test. */
  private static final String COMPILER = "compiler=missing.jar";

  private ScalaCheckLogs() {}

  static void clean() throws IOException {
    final String log = log("clean");
    expect(log.contains(EXIT_OK), "clean exits 0", log);
    expect(log.contains(NO_DIAGNOSTICS), "clean has no diagnostics", log);
  }

  static void strictFlags(final String dirty) throws IOException {
    CompilerChecks.strictFlagsLogs(log("strict_clean"), log("strict_dirty"), dirty);
    final String log = log("strict_deprecated");
    expect(log.contains(EXIT_FAILED), "strict flags fail deprecated use", log);
    expect(log.contains("is deprecated"), "deprecated use is reported in full", log);
    CompilerChecks.strictFlagsLogs(
        log("strict_clean"), log("strict_feature"), "implicitConversions");
  }

  static void wartremover() throws IOException {
    final String clean = log("wart_clean");
    expect(clean.contains(EXIT_OK), "warts accept clean code", clean);
    expect(clean.contains(NO_DIAGNOSTICS), "warts are silent on clean code", clean);
    for (final String[] row : new String[][] {{"bug", "Null"}, {"style", "Var"}}) {
      final String log = log("wart_" + row[0]);
      expect(log.contains(EXIT_FAILED), "warts fail the " + row[0] + " fixture", log);
      expect(log.contains(row[1]), "warts name the " + row[1] + " wart", log);
    }
    final String bogus = log("wart_bogus");
    expect(
        bogus.startsWith("failed: ") && bogus.contains("NoSuchWart"),
        "a wart name that does not load fails the check",
        bogus);
  }

  static void typeError() throws IOException {
    final String log = log("type_error");
    expect(log.contains(EXIT_FAILED), "error exits 1", log);
    expect(namesRelative(log, "type_error", "B.scala"), "file is relative to the cwd", log);
    expect(log.contains("\"line\":2,\"column\":29"), "UTF-16 column, tab not expanded", log);
    expect(log.contains("\"code\":\"scalac\""), "coarse code", log);
    expect(log.contains("\"tool\":\"scalac\""), "tool", log);
    expect(occurrences(log, "\"severity\":\"error\"") == 1, "exactly one error", log);
  }

  static void srcjar() throws IOException {
    final String log = log("srcjar");
    expect(log.contains(EXIT_FAILED), "srcjar error exits 1", log);
    expect(log.contains("gen.srcjar!/pkg/G.scala"), "srcjar entry named stably", log);
  }

  static void javaSource() throws IOException {
    final String log = log("java_source");
    expect(log.contains(EXIT_OK), "java symbols resolve without a false error", log);
  }

  static void malformed() {
    final String failure = failure(List.of("nonsense"));
    expect(failure.contains("malformed request line"), "a malformed request line fails", failure);
  }

  /** The message of the exception that {@code request} ends in before a compiler starts. */
  static String failure(final List<String> request) {
    final List<String> lines = new ArrayList<>(request);
    lines.add(COMPILER);
    try {
      return "no failure: " + ScalacCheck.check(lines);
    } catch (IOException err) {
      return String.valueOf(err.getMessage());
    }
  }
}
