package dx.quality.checktest;

import static dx.quality.checktest.CheckTestSupport.EXIT_FAILED;
import static dx.quality.checktest.CheckTestSupport.EXIT_OK;
import static dx.quality.checktest.CheckTestSupport.NO_DIAGNOSTICS;
import static dx.quality.checktest.CheckTestSupport.SOURCE;
import static dx.quality.checktest.CheckTestSupport.expect;
import static dx.quality.checktest.CheckTestSupport.with;
import static dx.quality.checktest.CheckTestSupport.write;

import java.io.IOException;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.Locale;
import java.util.regex.Pattern;

/** Compiler flag and plugin checks the javac, kotlinc, scalac and scala3 check tests share. */
public final class CompilerChecks {
  /** Separates the strict flags. */
  private static final Pattern SPACES = Pattern.compile(" +");

  private CompilerChecks() {}

  /** One check run over request lines, returning the rendered log. */
  @FunctionalInterface
  public interface Check {
    /** Runs the check on {@code request}. */
    String run(List<String> request) throws IOException;
  }

  /** The {@code STRICT_FLAGS} environment variable as one {@code <prefix>=<flag>} line each. */
  public static List<String> strictFlags(final String prefix) {
    final String flags = System.getenv("STRICT_FLAGS");
    if (flags == null || flags.isBlank()) {
      throw new AssertionError("STRICT_FLAGS is not set");
    }
    final List<String> lines = new ArrayList<>();
    for (final String flag : SPACES.splitAsStream(flags.trim()).toList()) {
      lines.add(prefix + "=" + flag);
    }
    return lines;
  }

  /** Checks that the strict flags pass clean code, fail dirty code and are all known flags. */
  public static void strictFlagsCheck(
      final Check check,
      final String prefix,
      final Path dir,
      final String extension,
      final String clean,
      final String dirty,
      final String message)
      throws IOException {
    final List<String> flags = strictFlags(prefix);
    final Path cleanFile = write(dir, "strict_clean/Clean." + extension, clean);
    final Path bad = write(dir, "strict_dirty/Dirty." + extension, dirty);
    strictFlagsLogs(
        check.run(with(List.of(SOURCE + cleanFile), flags)),
        check.run(with(List.of(SOURCE + bad), flags)),
        message);
  }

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
