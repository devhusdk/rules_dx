package dx.quality.scalac;

import static dx.quality.checktest.CheckTestSupport.EXIT_FAILED;
import static dx.quality.checktest.CheckTestSupport.EXIT_OK;
import static dx.quality.checktest.CheckTestSupport.expect;
import static dx.quality.checktest.CheckTestSupport.log;
import static dx.quality.checktest.CheckTestSupport.occurrences;

import java.io.IOException;

/** Warning cases of {@link ScalacCheckTest}. */
final class ScalacWarningCases {
  /** The log marker of a warning. */
  private static final String WARNING = "\"severity\":\"warning\"";

  private ScalacWarningCases() {}

  static void deprecation() throws IOException {
    final String log = log("deprecation");
    expect(log.contains(EXIT_OK), "warnings do not fail", log);
    expect(log.contains(WARNING), "deprecation warning", log);
    expect(log.contains("\"line\":3"), "warning line", log);
  }

  static void werror() throws IOException {
    final String log = log("werror");
    expect(log.contains(EXIT_FAILED), "werror exits 1", log);
    expect(log.contains(WARNING), "warning kept", log);
    expect(log.contains("\"code\":\"" + ScalacCheck.WERROR_CODE + "\""), "werror sentinel", log);
  }

  static void unused() throws IOException {
    final String log = log("unused");
    expect(log.contains(EXIT_OK), "unused code does not fail", log);
    expect(occurrences(log, WARNING) == 2, "one import and one private val", log);
    expect(log.contains("Unused import"), "unused import reported", log);
    expect(log.contains("is never used"), "unused private val reported", log);
  }

  static void unusedOverridesInfo() throws IOException {
    final String log = log("unused_info");
    expect(occurrences(log, WARNING) == 2, "last -Wconf keeps warnings", log);
  }

  private static void guard(final String name, final String message) throws IOException {
    final String log = log("guard_" + name);
    expect(log.contains(EXIT_FAILED), name + " fails under -Werror", log);
    expect(log.contains(message), name + " reported", log);
  }

  static void guards() throws IOException {
    guard("discard", "value of type scala.concurrent.Future[Int]");
    guard("statement", "value of type scala.concurrent.Future[Int]");
    guard("interpolator", "possible missing interpolator");
    guard("nonlocal", "return statement uses an exception");
  }
}
