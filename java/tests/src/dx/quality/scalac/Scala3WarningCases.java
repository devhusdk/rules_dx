package dx.quality.scalac;

import static dx.quality.checktest.CheckTestSupport.EXIT_FAILED;
import static dx.quality.checktest.CheckTestSupport.EXIT_OK;
import static dx.quality.checktest.CheckTestSupport.expect;
import static dx.quality.checktest.CheckTestSupport.log;
import static dx.quality.checktest.CheckTestSupport.occurrences;

import java.io.IOException;
import java.util.List;
import java.util.Locale;

/** Warning cases of {@link Scala3CheckTest}. */
final class Scala3WarningCases {
  private Scala3WarningCases() {}

  static void deprecation() throws IOException {
    final String log = log("deprecation");
    expect(log.contains(EXIT_OK), "warnings do not fail", log);
    expect(log.contains("\"severity\":\"warning\""), "deprecation warning", log);
    expect(log.contains("\"line\":3"), "warning line", log);
  }

  static void werror() throws IOException {
    final String log = log("werror");
    expect(log.contains(EXIT_FAILED), "werror exits 1", log);
    expect(log.contains("\"line\":3"), "the warning becomes an error at its line", log);
    expect(log.contains("\"severity\":\"error\""), "werror makes the warning an error", log);
  }

  static void unused() throws IOException {
    final String log = log("unused");
    expect(log.contains(EXIT_OK), "unused code does not fail", log);
    expect(
        occurrences(log, "\"severity\":\"warning\"") == 2, "one import and one private val", log);
    expect(
        occurrences(log.toLowerCase(Locale.ROOT), "unused") >= 2,
        "both warnings mention unused",
        log);
  }

  static void guards() throws IOException {
    for (final String name : List.of("discard", "statement")) {
      final String log = log("guard_" + name);
      expect(log.contains(EXIT_FAILED), name + " fails under -Werror", log);
      expect(log.contains("scala.concurrent.Future[Int]"), name + " reported", log);
    }
  }
}
