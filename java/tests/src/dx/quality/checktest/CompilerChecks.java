package dx.quality.checktest;

import static dx.quality.checktest.CheckTestSupport.EXIT_FAILED;
import static dx.quality.checktest.CheckTestSupport.EXIT_OK;
import static dx.quality.checktest.CheckTestSupport.NO_DIAGNOSTICS;
import static dx.quality.checktest.CheckTestSupport.expect;

import java.nio.file.Path;
import java.util.List;
import java.util.Locale;

/** Compiler flag and plugin checks the javac, kotlinc, scalac and scala3 check tests share. */
public final class CompilerChecks {
  private CompilerChecks() {}

  /** Checks the logs of the strict flags on clean code and on dirty code. */
  public static void strictFlagsLogs(
      final String okLog, final String badLog, final String message) {
    expect(okLog.contains(EXIT_OK), "strict flags accept clean code", okLog);
    expect(okLog.contains(NO_DIAGNOSTICS), "strict flags report nothing on clean code", okLog);
    expect(badLog.contains(EXIT_FAILED), "strict flags fail dirty code", badLog);
    expect(badLog.contains(message), "dirty code reports " + message, badLog);
    final String lower = badLog.toLowerCase(Locale.ROOT);
    for (final String complaint :
        List.of("bad option", "unknown option", "invalid flag", "unrecognized", "deprecated")) {
      expect(!lower.contains(complaint), "no flag complaint: " + complaint, badLog);
    }
  }

  /** The runfiles path an environment variable names. */
  public static String runfile(final String variable) {
    final String path = System.getenv(variable);
    if (path == null || path.isBlank()) {
      throw new AssertionError(variable + " is not set");
    }
    return Path.of(System.getenv("TEST_SRCDIR"), path).toString();
  }
}
